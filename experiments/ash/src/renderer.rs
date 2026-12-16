//! Vulkan-only renderer. Rectangles use vkCmdClearAttachments in a render pass:
//! intentionally no shader compiler, no OpenGL, and no wgpu abstraction.
use ash::{vk, Entry};
use pong_low_level_common::{viewport, App, BACKGROUND};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::{
    error::Error,
    ffi::{CStr, CString},
    rc::Rc,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
#[cfg(target_os = "macos")]
fn mac_surface_extensions(display: raw_window_handle::RawDisplayHandle) -> Result<Vec<*const std::ffi::c_char>> {
    match display {
        raw_window_handle::RawDisplayHandle::AppKit(_) => Ok(vec![
            ash::khr::surface::NAME.as_ptr(),
            ash::ext::metal_surface::NAME.as_ptr(),
        ]),
        _ => Err("Expected an AppKit display handle".into()),
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_surface_tests {
    use super::*;
    use raw_window_handle::{AppKitDisplayHandle, RawDisplayHandle, WindowsDisplayHandle};

    #[test]
    fn extensions_match_appkit_and_reject_other_display_handles() {
        let extensions = mac_surface_extensions(RawDisplayHandle::AppKit(AppKitDisplayHandle::new())).unwrap();
        assert_eq!(extensions, vec![ash::khr::surface::NAME.as_ptr(), ash::ext::metal_surface::NAME.as_ptr()]);
        assert!(mac_surface_extensions(RawDisplayHandle::Windows(WindowsDisplayHandle::new())).is_err());
    }
}

/// Separates actual present requests from swapchain recovery with no presentation.
pub struct DrawOutcome {
    pub resize: bool,
    pub presented: bool,
}
// Owns partially initialized Vulkan objects until Renderer takes over.
// Handles are recorded immediately after creation, so every fallible step
// destroys only objects that exist and in dependency order.
struct InitGuard {
    armed: bool,
    instance: ash::Instance,
    surface_api: ash::khr::surface::Instance,
    surface: Option<vk::SurfaceKHR>,
    device: Option<ash::Device>,
    pool: Option<vk::CommandPool>,
    acquired: Option<vk::Semaphore>,
    finished: Option<vk::Semaphore>,
    #[cfg(target_os = "macos")]
    metal_layer: Option<raw_window_metal::Layer>,
}
impl Drop for InitGuard {
    fn drop(&mut self) {
        if !self.armed { return; }
        unsafe {
            if let Some(device) = &self.device {
                if let Some(x) = self.finished { device.destroy_semaphore(x, None); }
                if let Some(x) = self.acquired { device.destroy_semaphore(x, None); }
                if let Some(x) = self.pool { device.destroy_command_pool(x, None); }
                device.destroy_device(None);
            }
            if let Some(surface) = self.surface { self.surface_api.destroy_surface(surface, None); }
            self.instance.destroy_instance(None);
        }
        // metal_layer remains retained until after surface destruction.
    }
}
pub struct Renderer {
    _entry: Entry,
    instance: ash::Instance,
    surface_api: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    #[cfg(target_os = "macos")]
    _metal_layer: raw_window_metal::Layer,
    // Retain the native window until after the Vulkan surface is destroyed.
    _window: Rc<winit::window::Window>,
    physical: vk::PhysicalDevice,
    device: ash::Device,
    queue: vk::Queue,
    swap_api: ash::khr::swapchain::Device,
    swap: vk::SwapchainKHR,
    extent: vk::Extent2D,
    views: Vec<vk::ImageView>,
    images: Vec<vk::Image>,
    format: vk::Format,
    capture_enabled: bool,
    readback: vk::Buffer,
    readback_memory: vk::DeviceMemory,
    pass: vk::RenderPass,
    frames: Vec<vk::Framebuffer>,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    acquired: vk::Semaphore,
    finished: vk::Semaphore,
}
impl Renderer {
    pub unsafe fn new(window: Rc<winit::window::Window>, capture_enabled: bool) -> Result<Self> {
        let entry=Entry::load().map_err(|e|format!("Vulkan loader unavailable ({e}). On macOS install/configure the official Vulkan SDK with MoltenVK; on Windows/Linux install a Vulkan-capable driver."))?;
        let name = CString::new("Pong ash")?;
        let app = vk::ApplicationInfo::default()
            .application_name(&name)
            .api_version(vk::API_VERSION_1_0);
        let display = window.display_handle()?.as_raw();
        #[cfg(target_os = "macos")]
        let mut extensions = mac_surface_extensions(display)?;
        #[cfg(not(target_os = "macos"))]
        let mut extensions = ash_window::enumerate_required_extensions(display)?.to_vec();
        let supported = entry.enumerate_instance_extension_properties(None)?;
        #[cfg(all(target_os = "linux", test))]
        let supported = private_vulkan_contract::instance_extensions(supported);
        let portability = supported.iter().any(|e| {
            CStr::from_ptr(e.extension_name.as_ptr()) == ash::khr::portability_enumeration::NAME
        });
        if portability {
            extensions.push(ash::khr::portability_enumeration::NAME.as_ptr());
        }
        // MoltenVK portability subset may require physical-device-properties2 on Vulkan 1.0.
        if supported.iter().any(|e| {
            CStr::from_ptr(e.extension_name.as_ptr())
                == ash::khr::get_physical_device_properties2::NAME
        }) {
            extensions.push(ash::khr::get_physical_device_properties2::NAME.as_ptr());
        }
        let flags = if portability {
            vk::InstanceCreateFlags::ENUMERATE_PORTABILITY_KHR
        } else {
            vk::InstanceCreateFlags::empty()
        };
        let instance = entry.create_instance(
            &vk::InstanceCreateInfo::default()
                .application_info(&app)
                .enabled_extension_names(&extensions)
                .flags(flags),
            None,
        )?;
        let surface_api = ash::khr::surface::Instance::new(&entry, &instance);
        let mut init = InitGuard {
            armed: true,
            instance: instance.clone(),
            surface_api: ash::khr::surface::Instance::new(&entry, &instance),
            surface: None,
            device: None,
            pool: None,
            acquired: None,
            finished: None,
            #[cfg(target_os = "macos")]
            metal_layer: None,
        };
        #[cfg(all(target_os = "linux", test))]
        private_vulkan_contract::fail_after(private_vulkan_contract::InitStage::Instance)?;
        #[cfg(target_os = "macos")]
        let surface = {
            let handle = match window.window_handle()?.as_raw() {
                raw_window_handle::RawWindowHandle::AppKit(handle) => handle,
                _ => return Err("Expected an AppKit window handle".into()),
            };
            // Called by winit's main-thread resumed handler. The NSView remains
            // alive while Renderer and its Vulkan surface exist.
            init.metal_layer = Some(raw_window_metal::Layer::from_ns_view(handle.ns_view));
            let layer = init.metal_layer.as_ref().unwrap();
            // Vulkan only consumes the opaque pointer; do not create a Rust
            // reference to the foreign Objective-C object.
            let info = vk::MetalSurfaceCreateInfoEXT {
                p_layer: layer.as_ptr().as_ptr().cast::<vk::CAMetalLayer>(),
                ..Default::default()
            };
            ash::ext::metal_surface::Instance::new(&entry, &instance)
                .create_metal_surface(&info, None)?
        };
        #[cfg(not(target_os = "macos"))]
        let handle = window.window_handle()?.as_raw();
        #[cfg(not(target_os = "macos"))]
        let create_surface = || ash_window::create_surface(&entry, &instance, display, handle, None);
        #[cfg(all(target_os = "linux", test))]
        let create_surface = || private_vulkan_contract::surface_creation(create_surface);
        #[cfg(not(target_os = "macos"))]
        let surface = create_surface()?;
        init.surface = Some(surface);
        #[cfg(all(target_os = "linux", test))]
        private_vulkan_contract::fail_after(private_vulkan_contract::InitStage::Surface)?;
        let mut selected = None;
        for p in instance.enumerate_physical_devices()? {
            let families = instance.get_physical_device_queue_family_properties(p);
            #[cfg(all(target_os = "linux", test))]
            let families = private_vulkan_contract::queue_families(families);
            for (index, q) in families.iter().enumerate() {
                let supports_present = || surface_api.get_physical_device_surface_support(p, index as u32, surface);
                #[cfg(all(target_os = "linux", test))]
                let supports_present = || private_vulkan_contract::present_support(supports_present);
                if q.queue_flags.contains(vk::QueueFlags::GRAPHICS) && supports_present()? {
                    let ext = instance.enumerate_device_extension_properties(p)?;
                    #[cfg(all(target_os = "linux", test))]
                    let ext = private_vulkan_contract::surface_extensions(ext);
                    if ext.iter().any(|e| {
                        CStr::from_ptr(e.extension_name.as_ptr()) == ash::khr::swapchain::NAME
                    }) {
                        selected = Some((p, index as u32));
                        break;
                    }
                }
            }
            if selected.is_some() {
                break;
            }
        }
        let (physical, family) =
            selected.ok_or("No Vulkan graphics/present queue with swapchain support")?;
        let props = instance.get_physical_device_properties(physical);
        eprintln!(
            "Vulkan device: {}",
            CStr::from_ptr(props.device_name.as_ptr()).to_string_lossy()
        );
        let priorities = [1.];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&priorities)];
        let mut device_ext = vec![ash::khr::swapchain::NAME.as_ptr()];
        if instance
            .enumerate_device_extension_properties(physical)?
            .iter()
            .any(|e| {
                CStr::from_ptr(e.extension_name.as_ptr()) == ash::khr::portability_subset::NAME
            })
        {
            device_ext.push(ash::khr::portability_subset::NAME.as_ptr());
        }
        let device = instance.create_device(
            physical,
            &vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_extension_names(&device_ext),
            None,
        )?;
        init.device = Some(device.clone());
        #[cfg(all(target_os = "linux", test))]
        private_vulkan_contract::fail_after(private_vulkan_contract::InitStage::Device)?;
        let queue = device.get_device_queue(family, 0);
        let swap_api = ash::khr::swapchain::Device::new(&instance, &device);
        let pool = device.create_command_pool(
            &vk::CommandPoolCreateInfo::default()
                .queue_family_index(family)
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
            None,
        )?;
        init.pool = Some(pool);
        #[cfg(all(target_os = "linux", test))]
        private_vulkan_contract::fail_after(private_vulkan_contract::InitStage::Pool)?;
        let cmd = device.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default()
                .command_pool(pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1),
        )?[0];
        let acquired = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
        init.acquired = Some(acquired);
        #[cfg(all(target_os = "linux", test))]
        private_vulkan_contract::fail_after(private_vulkan_contract::InitStage::AcquireSemaphore)?;
        let finished = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
        init.finished = Some(finished);
        #[cfg(all(target_os = "linux", test))]
        private_vulkan_contract::fail_after(private_vulkan_contract::InitStage::PresentSemaphore)?;
        #[cfg(target_os = "macos")]
        let metal_layer = init.metal_layer.take().expect("Metal layer initialized");
        init.armed = false;
        let mut r = Self {
            _entry: entry,
            instance,
            surface_api,
            surface,
            #[cfg(target_os = "macos")]
            _metal_layer: metal_layer,
            _window: window.clone(),
            physical,
            device,
            queue,
            swap_api,
            swap: vk::SwapchainKHR::null(),
            extent: vk::Extent2D::default(),
            views: vec![],
            images: vec![],
            format: vk::Format::UNDEFINED,
            capture_enabled,
            readback: vk::Buffer::null(),
            readback_memory: vk::DeviceMemory::null(),
            pass: vk::RenderPass::null(),
            frames: vec![],
            pool,
            cmd,
            acquired,
            finished,
        };
        let size = window.inner_size();
        r.resize(size.width, size.height)?;
        Ok(r)
    }
    unsafe fn clear_swap(&mut self) {
        if self.readback != vk::Buffer::null() {
            self.device.destroy_buffer(self.readback, None);
            self.readback = vk::Buffer::null();
        }
        if self.readback_memory != vk::DeviceMemory::null() {
            self.device.free_memory(self.readback_memory, None);
            self.readback_memory = vk::DeviceMemory::null();
        }
        self.images.clear();
        for f in self.frames.drain(..) {
            self.device.destroy_framebuffer(f, None);
        }
        if self.pass != vk::RenderPass::null() {
            self.device.destroy_render_pass(self.pass, None);
            self.pass = vk::RenderPass::null();
        }
        for v in self.views.drain(..) {
            self.device.destroy_image_view(v, None);
        }
        if self.swap != vk::SwapchainKHR::null() {
            self.swap_api.destroy_swapchain(self.swap, None);
            self.swap = vk::SwapchainKHR::null();
        }
    }
    pub unsafe fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.device.device_wait_idle()?;
        self.clear_swap();
        let caps = self
            .surface_api
            .get_physical_device_surface_capabilities(self.physical, self.surface)?;
        let formats = self
            .surface_api
            .get_physical_device_surface_formats(self.physical, self.surface)?;
        #[cfg(all(target_os = "linux", test))]
        let formats = private_vulkan_contract::surface_formats(formats);
        let mut format = *formats
            .iter()
            .find(|f| f.format == vk::Format::B8G8R8A8_UNORM)
            .or(formats.first())
            .ok_or("No Vulkan surface formats")?;
        #[cfg(all(target_os = "linux", test))]
        private_vulkan_contract::surface_format(&mut format, &formats);
        if format.format == vk::Format::UNDEFINED {
            format.format = vk::Format::B8G8R8A8_UNORM;
        }
        #[cfg(all(target_os = "linux", test))]
        let caps = private_vulkan_contract::swapchain_limits(caps, width, height);
        self.extent = if caps.current_extent.width != u32::MAX {
            caps.current_extent
        } else {
            vk::Extent2D {
                width: width.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                height: height.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
            }
        };
        let count = (caps.min_image_count + 1).min(if caps.max_image_count == 0 {
            u32::MAX
        } else {
            caps.max_image_count
        });
        let alpha = [
            vk::CompositeAlphaFlagsKHR::OPAQUE,
            vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
            vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
            vk::CompositeAlphaFlagsKHR::INHERIT,
        ]
        .into_iter()
        .find(|a| caps.supported_composite_alpha.contains(*a))
        .ok_or("No composite alpha mode")?;
        #[cfg(all(target_os = "linux", test))]
        let caps = private_vulkan_contract::capture_caps(caps);
        let mut usage = vk::ImageUsageFlags::COLOR_ATTACHMENT;
        if self.capture_enabled {
            if !caps
                .supported_usage_flags
                .contains(vk::ImageUsageFlags::TRANSFER_SRC)
            {
                return Err(
                    "Surface cannot copy app-owned swapchain images; scripted capture unsupported"
                        .into(),
                );
            }
            if !supported_capture_format(format.format) {
                return Err(format!("Unsupported capture format: {:?}", format.format).into());
            }
            usage |= vk::ImageUsageFlags::TRANSFER_SRC;
        }
        #[cfg(all(target_os = "linux", test))]
        private_vulkan_contract::assert_real_format_before_native_call();
        self.format = format.format;
        self.swap = self.swap_api.create_swapchain(
            &vk::SwapchainCreateInfoKHR::default()
                .surface(self.surface)
                .min_image_count(count)
                .image_format(format.format)
                .image_color_space(format.color_space)
                .image_extent(self.extent)
                .image_array_layers(1)
                .image_usage(usage)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(caps.current_transform)
                .composite_alpha(alpha)
                .present_mode(vk::PresentModeKHR::FIFO)
                .clipped(true),
            None,
        )?;
        let attachments = [vk::AttachmentDescription::default()
            .format(format.format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let refs = [vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let sub = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&refs)];
        let deps = [vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)];
        self.pass = self.device.create_render_pass(
            &vk::RenderPassCreateInfo::default()
                .attachments(&attachments)
                .subpasses(&sub)
                .dependencies(&deps),
            None,
        )?;
        self.images = self.swap_api.get_swapchain_images(self.swap)?;
        for &image in &self.images {
            let range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1);
            let view = self.device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format.format)
                    .subresource_range(range),
                None,
            )?;
            self.views.push(view);
            self.frames.push(
                self.device.create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(self.pass)
                        .attachments(&[view])
                        .width(self.extent.width)
                        .height(self.extent.height)
                        .layers(1),
                    None,
                )?,
            );
        }
        if self.capture_enabled {
            let size = u64::from(self.extent.width) * u64::from(self.extent.height) * 4;
            self.readback = self.device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::TRANSFER_DST)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let requirements = self.device.get_buffer_memory_requirements(self.readback);
            #[cfg(all(target_os = "linux", test))]
            let requirements = private_vulkan_contract::capture_memory(requirements);
            let properties = self
                .instance
                .get_physical_device_memory_properties(self.physical);
            let memory_type = (0..properties.memory_type_count)
                .find(|&i| {
                    requirements.memory_type_bits & (1 << i) != 0
                        && properties.memory_types[i as usize].property_flags.contains(
                            vk::MemoryPropertyFlags::HOST_VISIBLE
                                | vk::MemoryPropertyFlags::HOST_COHERENT,
                        )
                })
                .ok_or("No host-visible coherent capture memory")?;
            self.readback_memory = self.device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )?;
            self.device
                .bind_buffer_memory(self.readback, self.readback_memory, 0)?;
        }
        Ok(())
    }
    pub unsafe fn draw(
        &mut self,
        app: &App,
        capture: &mut Option<std::path::PathBuf>,
    ) -> Result<DrawOutcome> {
        if self.swap == vk::SwapchainKHR::null() {
            return Ok(DrawOutcome {
                resize: false,
                presented: false,
            });
        }
        // Intentionally serialize this learning baseline; queue idle also makes presentation
        // semaphore reuse safe. Production engines use per-frame/per-image sync instead.
        self.device.queue_wait_idle(self.queue)?;
        let acquire = || self.swap_api.acquire_next_image(
            self.swap,
            u64::MAX,
            self.acquired,
            vk::Fence::null(),
        );
        #[cfg(all(target_os = "linux", test))]
        let acquire = || private_vulkan_contract::acquire_result(acquire);
        let (index, suboptimal) = match acquire() {
            Ok(v) => v,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                return Ok(DrawOutcome {
                    resize: true,
                    presented: false,
                })
            }
            Err(e) => return Err(e.into()),
        };
        self.device
            .reset_command_buffer(self.cmd, vk::CommandBufferResetFlags::empty())?;
        self.device
            .begin_command_buffer(self.cmd, &vk::CommandBufferBeginInfo::default())?;
        let color = |c: [u8; 3]| vk::ClearColorValue {
            float32: [
                c[0] as f32 / 255.,
                c[1] as f32 / 255.,
                c[2] as f32 / 255.,
                1.,
            ],
        };
        let clear = [vk::ClearValue {
            color: color(BACKGROUND),
        }];
        self.device.cmd_begin_render_pass(
            self.cmd,
            &vk::RenderPassBeginInfo::default()
                .render_pass(self.pass)
                .framebuffer(self.frames[index as usize])
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: self.extent,
                })
                .clear_values(&clear),
            vk::SubpassContents::INLINE,
        );
        let (s, ox, oy) = viewport(self.extent.width, self.extent.height);
        for r in app.rectangles() {
            let x = (ox + r.x * s).max(0.) as i32;
            let y = (oy + r.y * s).max(0.) as i32;
            let right = ((ox + (r.x + r.w) * s).ceil() as u32).min(self.extent.width);
            let bottom = ((oy + (r.y + r.h) * s).ceil() as u32).min(self.extent.height);
            if right <= x as u32 || bottom <= y as u32 {
                continue;
            }
            let a = [vk::ClearAttachment::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .color_attachment(0)
                .clear_value(vk::ClearValue {
                    color: color(r.color),
                })];
            let rect = [vk::ClearRect::default()
                .rect(vk::Rect2D {
                    offset: vk::Offset2D { x, y },
                    extent: vk::Extent2D {
                        width: right - x as u32,
                        height: bottom - y as u32,
                    },
                })
                .base_array_layer(0)
                .layer_count(1)];
            self.device.cmd_clear_attachments(self.cmd, &a, &rect);
        }
        self.device.cmd_end_render_pass(self.cmd);
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(1)
            .layer_count(1);
        let barrier = vk::ImageMemoryBarrier::default()
            .image(self.images[index as usize])
            .subresource_range(range)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE);
        if capture.is_some() {
            self.device.cmd_pipeline_barrier(
                self.cmd,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier
                    .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_READ)],
            );
            // buffer_row_length=0 means tightly packed rows; unlike linear images,
            // this copy has no implementation-specific mapped image row pitch.
            self.device.cmd_copy_image_to_buffer(
                self.cmd,
                self.images[index as usize],
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                self.readback,
                &[vk::BufferImageCopy::default()
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width: self.extent.width,
                        height: self.extent.height,
                        depth: 1,
                    })],
            );
            self.device.cmd_pipeline_barrier(
                self.cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST | vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[vk::BufferMemoryBarrier::default()
                    .buffer(self.readback)
                    .size(vk::WHOLE_SIZE)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::HOST_READ)],
                &[barrier
                    .old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                    .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                    .src_access_mask(vk::AccessFlags::TRANSFER_READ)],
            );
        } else {
            self.device.cmd_pipeline_barrier(
                self.cmd,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier.new_layout(vk::ImageLayout::PRESENT_SRC_KHR)],
            );
        }
        self.device.end_command_buffer(self.cmd)?;
        let waits = [self.acquired];
        let stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let cmds = [self.cmd];
        let signals = [self.finished];
        let submit = [vk::SubmitInfo::default()
            .wait_semaphores(&waits)
            .wait_dst_stage_mask(&stages)
            .command_buffers(&cmds)
            .signal_semaphores(&signals)];
        self.device
            .queue_submit(self.queue, &submit, vk::Fence::null())?;
        if let Some(path) = capture.as_ref() {
            // Only map after this frame's transfer completes; never read a previous frame.
            self.device.queue_wait_idle(self.queue)?;
            let size = self.extent.width as usize * self.extent.height as usize * 4;
            let mapped = self.device.map_memory(
                self.readback_memory,
                0,
                size as u64,
                vk::MemoryMapFlags::empty(),
            )?;
            let pixels = packed_rgb(
                std::slice::from_raw_parts(mapped.cast::<u8>(), size),
                self.format,
            );
            self.device.unmap_memory(self.readback_memory);
            pong_scenario::Demo::save_rgb(path, &pixels, self.extent.width, self.extent.height);
            *capture = None;
        }
        let presentation = self.swap_api.queue_present(
            self.queue,
            &vk::PresentInfoKHR::default()
                .wait_semaphores(&signals)
                .swapchains(&[self.swap])
                .image_indices(&[index]),
        );
        #[cfg(all(target_os = "linux", test))]
        let presentation = private_vulkan_contract::present_result(presentation);
        match presentation {
            Ok(v) => Ok(DrawOutcome {
                resize: v || suboptimal,
                presented: true,
            }),
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(DrawOutcome {
                resize: true,
                presented: false,
            }),
            Err(e) => Err(e.into()),
        }
    }
}
impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            self.clear_swap();
            self.device.destroy_semaphore(self.acquired, None);
            self.device.destroy_semaphore(self.finished, None);
            self.device.destroy_command_pool(self.pool, None);
            self.device.destroy_device(None);
            self.surface_api.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
    }
}

fn supported_capture_format(format: vk::Format) -> bool {
    matches!(
        format,
        vk::Format::B8G8R8A8_UNORM
            | vk::Format::B8G8R8A8_SRGB
            | vk::Format::R8G8B8A8_UNORM
            | vk::Format::R8G8B8A8_SRGB
    )
}
fn packed_rgb(bytes: &[u8], format: vk::Format) -> Vec<u32> {
    assert!(supported_capture_format(format));
    assert_eq!(bytes.len() % 4, 0);
    let bgra = matches!(
        format,
        vk::Format::B8G8R8A8_UNORM | vk::Format::B8G8R8A8_SRGB
    );
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let (r, b) = if bgra { (p[2], p[0]) } else { (p[0], p[2]) };
            (u32::from(r) << 16) | (u32::from(p[1]) << 8) | u32::from(b)
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_preserves_row_order_and_swizzles_bgra() {
        let bytes = [3, 2, 1, 255, 6, 5, 4, 128];
        assert_eq!(
            packed_rgb(&bytes, vk::Format::B8G8R8A8_UNORM),
            [0x010203, 0x040506]
        );
        assert_eq!(
            packed_rgb(&bytes, vk::Format::R8G8B8A8_SRGB),
            [0x030201, 0x060504]
        );
    }
    #[test]
    fn rejects_non_eight_bit_formats() {
        assert!(!supported_capture_format(
            vk::Format::A2B10G10R10_UNORM_PACK32
        ));
        assert!(!supported_capture_format(vk::Format::UNDEFINED));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod private_vulkan_contract {
    use super::*;
    use winit::{dpi::LogicalSize, event_loop::EventLoop, platform::x11::EventLoopBuilderExtX11};

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) enum InitStage {
        Instance,
        SurfaceCall,
        Surface,
        Device,
        Pool,
        AcquireSemaphore,
        PresentSemaphore,
    }

    thread_local! {
        static FAIL_INIT_AFTER: std::cell::Cell<Option<InitStage>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn fail_after(stage: InitStage) -> Result<()> {
        FAIL_INIT_AFTER.with(|next| {
            if next.get() == Some(stage) {
                next.set(None);
                return Err(format!("test stopped after {stage:?}").into());
            }
            Ok(())
        })
    }

    pub(super) fn surface_creation(
        real: impl FnOnce() -> std::result::Result<vk::SurfaceKHR, vk::Result>,
    ) -> std::result::Result<vk::SurfaceKHR, vk::Result> {
        if FAIL_INIT_AFTER.get() == Some(InitStage::SurfaceCall) {
            FAIL_INIT_AFTER.set(None);
            return Err(vk::Result::ERROR_SURFACE_LOST_KHR);
        }
        real()
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    #[allow(deprecated)]
    fn partial_initialization_failures_can_reopen_and_render() {
        assert!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let window = Rc::new(event_loop.create_window(
            winit::window::Window::default_attributes()
                .with_title("Ash private initialization cleanup")
                .with_inner_size(LogicalSize::new(480., 300.)),
        ).unwrap());
        for stage in [
            InitStage::Instance,
            InitStage::SurfaceCall,
            InitStage::Surface,
            InitStage::Device,
            InitStage::Pool,
            InitStage::AcquireSemaphore,
            InitStage::PresentSemaphore,
        ] {
            FAIL_INIT_AFTER.set(Some(stage));
            let error = match unsafe { Renderer::new(window.clone(), false) } {
                Ok(_) => panic!("expected injected initialization failure after {stage:?}"),
                Err(error) => error,
            };
            if stage == InitStage::SurfaceCall {
                assert_eq!(error.downcast_ref::<vk::Result>(), Some(&vk::Result::ERROR_SURFACE_LOST_KHR));
            } else {
                assert_eq!(error.to_string(), format!("test stopped after {stage:?}"));
            }
            assert_eq!(FAIL_INIT_AFTER.get(), None);
            let mut recovered = unsafe { Renderer::new(window.clone(), false) }.unwrap();
            let result = unsafe { recovered.draw(&App::default(), &mut None) }.unwrap();
            assert!(result.presented, "could not draw after {stage:?}");
        }
    }

    thread_local! {
        static HIDE_SURFACE_FORMATS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static HIDE_MEMORY_TYPES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static HIDE_TRANSFER_SRC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    pub(super) fn surface_formats(mut formats: Vec<vk::SurfaceFormatKHR>) -> Vec<vk::SurfaceFormatKHR> {
        if HIDE_SURFACE_FORMATS.replace(false) {
            assert!(!formats.is_empty());
            formats.clear();
        }
        formats
    }

    pub(super) fn capture_caps(mut caps: vk::SurfaceCapabilitiesKHR) -> vk::SurfaceCapabilitiesKHR {
        if HIDE_TRANSFER_SRC.replace(false) {
            assert!(caps.supported_usage_flags.contains(vk::ImageUsageFlags::TRANSFER_SRC));
            caps.supported_usage_flags &= !vk::ImageUsageFlags::TRANSFER_SRC;
        }
        caps
    }

    pub(super) fn capture_memory(mut requirements: vk::MemoryRequirements) -> vk::MemoryRequirements {
        if HIDE_MEMORY_TYPES.replace(false) {
            assert_ne!(requirements.memory_type_bits, 0);
            requirements.memory_type_bits = 0;
        }
        requirements
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    #[allow(deprecated)]
    fn surface_rejection_does_not_leave_a_stale_swapchain_or_block_recovery() {
        assert!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let window = Rc::new(event_loop.create_window(
            winit::window::Window::default_attributes()
                .with_title("Ash private surface capabilities")
                .with_inner_size(LogicalSize::new(480., 300.)),
        ).unwrap());
        let size = window.inner_size();
        let app = App::default();
        let mut renderer = unsafe { Renderer::new(window, true) }.unwrap();
        for (case, error) in [
            (0, "No Vulkan surface formats"),
            (1, "Surface cannot copy app-owned swapchain images; scripted capture unsupported"),
            (2, "No host-visible coherent capture memory"),
            (3, "Unsupported capture format: A2B10G10R10_UNORM_PACK32"),
        ] {
            HIDE_SURFACE_FORMATS.set(case == 0);
            HIDE_TRANSFER_SRC.set(case == 1);
            HIDE_MEMORY_TYPES.set(case == 2);
            UNSUPPORTED_CAPTURE_FORMAT.set(case == 3);
            let result = unsafe { renderer.resize(size.width, size.height) };
            assert_eq!(result.unwrap_err().to_string(), error);
            UNSUPPORTED_CAPTURE_FORMAT.set(false);
            if case == 2 {
                // Buffer creation happened, but no invalid allocation or bind took place.
                assert_ne!(renderer.readback, vk::Buffer::null());
                assert_eq!(renderer.readback_memory, vk::DeviceMemory::null());
            } else {
                assert_eq!(renderer.swap, vk::SwapchainKHR::null());
                let unavailable = unsafe { renderer.draw(&app, &mut None) }.unwrap();
                assert!(!unavailable.presented);
            }
            unsafe { renderer.resize(size.width, size.height) }.unwrap();
            assert!(unsafe { renderer.draw(&app, &mut None) }.unwrap().presented);
        }
    }

    #[derive(Clone, Copy)]
    enum FrameStatus {
        AcquireError(vk::Result),
        AcquireSuboptimal,
        PresentSuboptimal,
        PresentError(vk::Result),
    }

    thread_local! {
        static FRAME_STATUS: std::cell::Cell<Option<FrameStatus>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn acquire_result(
        real: impl FnOnce() -> std::result::Result<(u32, bool), vk::Result>,
    ) -> std::result::Result<(u32, bool), vk::Result> {
        match FRAME_STATUS.get() {
            Some(FrameStatus::AcquireError(error)) => {
                FRAME_STATUS.set(None);
                // No driver call: do not acquire an image or signal its semaphore.
                Err(error)
            }
            Some(FrameStatus::AcquireSuboptimal) => {
                FRAME_STATUS.set(None);
                real().map(|(index, _)| (index, true))
            }
            _ => real(),
        }
    }

    pub(super) fn present_result(real: std::result::Result<bool, vk::Result>) -> std::result::Result<bool, vk::Result> {
        // Require a real present first, so no image or semaphore is abandoned.
        real.and_then(|suboptimal| match FRAME_STATUS.take() {
            Some(FrameStatus::PresentSuboptimal) => Ok(true),
            Some(FrameStatus::PresentError(error)) => Err(error),
            None => Ok(suboptimal),
            _ => panic!("acquire fixture was not consumed"),
        })
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    #[allow(deprecated)]
    fn frame_status_requests_rebuild_or_propagates_error() {
        assert!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let window = Rc::new(event_loop.create_window(
            winit::window::Window::default_attributes()
                .with_title("Ash private frame status")
                .with_inner_size(LogicalSize::new(480., 300.)),
        ).unwrap());
        let size = window.inner_size();
        let app = App::default();
        let stale = vk::Result::ERROR_OUT_OF_DATE_KHR;
        let lost = vk::Result::ERROR_SURFACE_LOST_KHR;
        for (status, presented, expected_error) in [
            (FrameStatus::AcquireError(stale), false, None),
            (FrameStatus::AcquireSuboptimal, true, None),
            (FrameStatus::PresentSuboptimal, true, None),
            (FrameStatus::PresentError(stale), false, None),
            (FrameStatus::AcquireError(lost), false, Some(lost)),
            (FrameStatus::PresentError(lost), false, Some(lost)),
        ] {
            let mut renderer = unsafe { Renderer::new(window.clone(), false) }.unwrap();
            let old_swap = renderer.swap;
            FRAME_STATUS.set(Some(status));
            let result = unsafe { renderer.draw(&app, &mut None) };
            assert!(FRAME_STATUS.get().is_none());
            if let Some(expected) = expected_error {
                let Err(error) = result else { panic!("surface loss must be returned"); };
                assert_eq!(error.downcast_ref::<vk::Result>(), Some(&expected));
            } else {
                let frame = result.unwrap();
                assert!(frame.resize);
                assert_eq!(frame.presented, presented);
                assert_eq!(renderer.swap, old_swap);
                unsafe { renderer.resize(size.width, size.height) }.unwrap();
                assert!(unsafe { renderer.draw(&app, &mut None) }.unwrap().presented);
            }
        }
    }

    #[derive(Clone, Copy)]
    enum FrontendFailure {
        ResizeEvent,
        RedrawResize,
        Draw,
    }

    fn frontend_failure_case(failure: FrontendFailure) {
        use crate::Frontend;
        use winit::{application::ApplicationHandler, event::WindowEvent,
                    event_loop::ActiveEventLoop, window::WindowId};

        struct Probe {
            frontend: Frontend,
            failure: FrontendFailure,
            checked: bool,
        }

        impl ApplicationHandler for Probe {
            fn resumed(&mut self, active: &ActiveEventLoop) {
                self.frontend.resumed(active);
                assert!(!self.frontend.failed);
                let owned = self.frontend.window.as_ref().unwrap().clone();
                self.frontend.resumed(active);
                assert_eq!(self.frontend.window.as_ref().unwrap().id(), owned.id());
                owned.request_redraw();
            }

            fn window_event(&mut self, active: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
                let f = &mut self.frontend;
                if !matches!(event, WindowEvent::RedrawRequested) {
                    f.window_event(active, id, event);
                    return;
                }
                assert!(!self.checked);
                let owned = f.window.take().unwrap();
                assert_eq!(id, owned.id());
                f.window_event(active, id, WindowEvent::RedrawRequested);
                let size = owned.inner_size();
                f.window = Some(owned);
                let renderer = f.renderer.take().unwrap();
                f.window_event(active, id, WindowEvent::Resized(size));
                f.window_event(active, id, WindowEvent::RedrawRequested);
                assert!(!f.failed && !active.exiting());
                f.renderer = Some(renderer);

                if matches!(self.failure, FrontendFailure::RedrawResize) {
                    FRAME_STATUS.set(Some(FrameStatus::AcquireError(vk::Result::ERROR_OUT_OF_DATE_KHR)));
                    f.window_event(active, id, WindowEvent::RedrawRequested);
                    assert!(FRAME_STATUS.get().is_none());
                    assert!(!f.failed && !active.exiting(), "normal swapchain rebuild should recover");
                }

                match self.failure {
                    FrontendFailure::ResizeEvent => {
                        HIDE_SURFACE_FORMATS.set(true);
                        f.window_event(active, id, WindowEvent::Resized(size));
                        assert!(!HIDE_SURFACE_FORMATS.get());
                    }
                    FrontendFailure::RedrawResize => {
                        HIDE_SURFACE_FORMATS.set(true);
                        FRAME_STATUS.set(Some(FrameStatus::AcquireError(vk::Result::ERROR_OUT_OF_DATE_KHR)));
                        f.window_event(active, id, WindowEvent::RedrawRequested);
                        assert!(!HIDE_SURFACE_FORMATS.get() && FRAME_STATUS.get().is_none());
                    }
                    FrontendFailure::Draw => {
                        FRAME_STATUS.set(Some(FrameStatus::AcquireError(vk::Result::ERROR_SURFACE_LOST_KHR)));
                        f.window_event(active, id, WindowEvent::RedrawRequested);
                        assert!(FRAME_STATUS.get().is_none());
                    }
                }
                assert!(f.failed && active.exiting(), "fatal renderer errors must stop the frontend");
                self.checked = true;
            }
        }

        assert!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let mut probe = Probe { frontend: Frontend::default(), failure, checked: false };
        event_loop.run_app(&mut probe).unwrap();
        assert!(probe.checked && probe.frontend.failed);
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    fn fatal_resize_event_exits_frontend() {
        frontend_failure_case(FrontendFailure::ResizeEvent);
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    fn fatal_rebuild_exits_frontend_after_recoverable_redraw() {
        frontend_failure_case(FrontendFailure::RedrawResize);
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    fn fatal_draw_exits_frontend() {
        frontend_failure_case(FrontendFailure::Draw);
    }

    fn run_owned<F: FnOnce(&mut crate::Frontend, &winit::event_loop::ActiveEventLoop, winit::window::WindowId)>(
        capture: bool, exercise: F,
    ) {
        use winit::{application::ApplicationHandler, event::WindowEvent,
                    event_loop::ActiveEventLoop, window::WindowId};
        struct Callback<F> {
            frontend: crate::Frontend,
            exercise: Option<F>,
        }
        impl<F: FnOnce(&mut crate::Frontend, &ActiveEventLoop, WindowId)> ApplicationHandler for Callback<F> {
            fn resumed(&mut self, active: &ActiveEventLoop) {
                self.frontend.resumed(active);
                assert!(!self.frontend.failed);
                self.frontend.window.as_ref().unwrap().request_redraw();
            }
            fn window_event(&mut self, active: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
                if matches!(event, WindowEvent::RedrawRequested) {
                    assert_eq!(self.frontend.window.as_ref().unwrap().id(), id);
                    self.exercise.take().unwrap()(&mut self.frontend, active, id);
                    assert!(active.exiting());
                }
            }
        }
        assert!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let loop_ = builder.build().unwrap();
        let mut callback = Callback {
            frontend: crate::Frontend { capture_enabled: capture, ..Default::default() },
            exercise: Some(exercise),
        };
        loop_.run_app(&mut callback).unwrap();
        assert!(callback.exercise.is_none() && !callback.frontend.failed);
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    fn terminal_replay_retries_its_frame_before_exiting() {
        use winit::{application::ApplicationHandler, event::WindowEvent};
        run_owned(true, |f, active, id| {
            let directory = std::env::current_dir().unwrap().join("ash-terminal-retry");
            std::fs::create_dir(&directory).unwrap();
            let mut demo = pong_scenario::Demo::new(Some(directory));
            let mut path = None;
            for _ in 0..400 {
                demo.advance(&mut f.app.game, 0.1);
                path = demo.capture_path();
                if demo.finished() {
                    break;
                }
            }
            assert!(demo.finished());
            let path = path.expect("the final replay frame is a checkpoint");
            f.pending_capture = Some(path.clone());
            f.demo = Some(demo);
            f.window_event(active, id, WindowEvent::Focused(false));
            FRAME_STATUS.set(Some(FrameStatus::AcquireError(vk::Result::ERROR_OUT_OF_DATE_KHR)));
            f.window_event(active, id, WindowEvent::RedrawRequested);
            assert!(FRAME_STATUS.get().is_none() && !active.exiting());
            assert_eq!(f.pending_capture.as_ref(), Some(&path));
            assert!(!path.exists(), "unpresentable replay frame must not write a stale image");
            f.window_event(active, id, WindowEvent::RedrawRequested);
            assert!(f.pending_capture.is_none());
            assert!(std::fs::read(path).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(active.exiting());
        });
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    fn benchmark_ignores_unpresented_frame_and_reseeds_finished_scenario() {
        use winit::{application::ApplicationHandler, event::WindowEvent};
        run_owned(false, |f, active, id| {
            f.benchmarking = true;
            while !f.scenario.finished() {
                f.scenario.advance(&mut f.app.game);
            }
            f.accumulator = pong_scenario::STEP;
            f.window_event(active, id, WindowEvent::Focused(false));
            FRAME_STATUS.set(Some(FrameStatus::AcquireError(vk::Result::ERROR_OUT_OF_DATE_KHR)));
            f.window_event(active, id, WindowEvent::RedrawRequested);
            assert!(FRAME_STATUS.get().is_none() && !active.exiting());
            assert!(!f.scenario.finished());
            assert!((1..1440).contains(&f.scenario.tick()));
            assert!(f.benchmark.is_none(), "unpresented frames must not start the sampler");
            f.window_event(active, id, WindowEvent::RedrawRequested);
            assert!(f.benchmark.is_some());
            active.exit();
        });
    }

    thread_local! {
        static HIDE_PORTABILITY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static HIDE_GRAPHICS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static HIDE_PRESENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static HIDE_SWAPCHAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static UNSUPPORTED_CAPTURE_FORMAT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static USE_FALLBACK_LIMITS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    fn has_extension(extension: &vk::ExtensionProperties, name: &CStr) -> bool {
        extension.extension_name_as_c_str().is_ok_and(|value| value == name)
    }

    pub(super) fn instance_extensions(mut extensions: Vec<vk::ExtensionProperties>) -> Vec<vk::ExtensionProperties> {
        if HIDE_PORTABILITY.get() {
            extensions.retain(|extension| !has_extension(extension, ash::khr::portability_enumeration::NAME));
        }
        extensions
    }

    pub(super) fn queue_families(mut families: Vec<vk::QueueFamilyProperties>) -> Vec<vk::QueueFamilyProperties> {
        if HIDE_GRAPHICS.get() {
            for queue in &mut families {
                queue.queue_flags &= !vk::QueueFlags::GRAPHICS;
            }
        }
        families
    }

    pub(super) fn present_support(
        actual: impl FnOnce() -> std::result::Result<bool, vk::Result>,
    ) -> std::result::Result<bool, vk::Result> {
        actual().map(|available| available && !HIDE_PRESENT.get())
    }

    pub(super) fn surface_extensions(mut extensions: Vec<vk::ExtensionProperties>) -> Vec<vk::ExtensionProperties> {
        if HIDE_SWAPCHAIN.get() {
            extensions.retain(|extension| !has_extension(extension, ash::khr::swapchain::NAME));
        }
        extensions
    }

    pub(super) fn assert_real_format_before_native_call() {
        assert!(!UNSUPPORTED_CAPTURE_FORMAT.get(), "a synthetic format must never reach Vulkan");
    }

    pub(super) fn surface_format(
        format: &mut vk::SurfaceFormatKHR, formats: &[vk::SurfaceFormatKHR],
    ) {
        if UNSUPPORTED_CAPTURE_FORMAT.get() {
            format.format = vk::Format::A2B10G10R10_UNORM_PACK32;
        } else if USE_FALLBACK_LIMITS.get() {
            // The fixture's replacement must resolve back to a pair the real surface advertised.
            assert!(formats.iter().any(|candidate|
                candidate.format == vk::Format::B8G8R8A8_UNORM &&
                candidate.color_space == format.color_space));
            format.format = vk::Format::UNDEFINED;
        }
    }

    pub(super) fn swapchain_limits(
        mut caps: vk::SurfaceCapabilitiesKHR, width: u32, height: u32,
    ) -> vk::SurfaceCapabilitiesKHR {
        if USE_FALLBACK_LIMITS.replace(false) {
            assert_eq!((width, height), (caps.current_extent.width, caps.current_extent.height));
            assert!((caps.min_image_extent.width..=caps.max_image_extent.width).contains(&width));
            assert!((caps.min_image_extent.height..=caps.max_image_extent.height).contains(&height));
            assert!(caps.max_image_count == 0 || caps.min_image_count <= caps.max_image_count);
            // Exercise fallback selection, but the driver still receives its actual extent
            // and an actually supported image count.
            caps.current_extent.width = u32::MAX;
            caps.max_image_count = caps.min_image_count;
        }
        caps
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    #[allow(deprecated)]
    fn selects_compatible_queue_and_supported_swapchain_fallbacks() {
        assert!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let window = Rc::new(event_loop.create_window(
            winit::window::Window::default_attributes()
                .with_title("Ash private fallback selection")
                .with_inner_size(LogicalSize::new(480., 300.)),
        ).unwrap());
        HIDE_PORTABILITY.set(true);
        for capability in [&HIDE_GRAPHICS, &HIDE_PRESENT, &HIDE_SWAPCHAIN] {
            capability.set(true);
            let error = match unsafe { Renderer::new(window.clone(), false) } {
                Ok(_) => panic!("must reject queues without a required capability"),
                Err(error) => error,
            };
            assert_eq!(error.to_string(), "No Vulkan graphics/present queue with swapchain support");
            capability.set(false);
        }
        let mut renderer = unsafe { Renderer::new(window.clone(), false) }.unwrap();
        HIDE_PORTABILITY.set(false);
        let size = window.inner_size();
        USE_FALLBACK_LIMITS.set(true);
        unsafe { renderer.resize(size.width, size.height) }.unwrap();
        assert!(!USE_FALLBACK_LIMITS.get());
        assert_eq!(renderer.format, vk::Format::B8G8R8A8_UNORM);
        assert_eq!((renderer.extent.width, renderer.extent.height), (size.width, size.height));
        assert!(unsafe { renderer.draw(&App::default(), &mut None) }.unwrap().presented);
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    fn zero_area_edges_do_not_leave_a_phantom_ball() {
        run_owned(true, |f, active, _| {
            let dir = std::env::current_dir().unwrap().join("ash-clipped-frames");
            std::fs::create_dir(&dir).unwrap();
            f.app.game.start(); // Ready overlays the center, hiding the control frame.
            let game = &mut f.app.game;
            let centered = (game.ball.x, game.ball.y);
            let renderer = f.renderer.as_mut().unwrap();
            // A ball exactly at the left exit has no horizontal pixels. Also prove
            // the renderer handles a defensive out-of-view vertical snapshot.
            assert_eq!(renderer.extent.width * 5, renderer.extent.height * 9);
            let frames = [(-pong_low_level_common::BALL, centered.1), (centered.0, -pong_low_level_common::BALL), centered]
                .into_iter()
                .enumerate()
                .map(|(i, (x, y))| {
                    f.app.game.ball.x = x;
                    f.app.game.ball.y = y;
                    let path = dir.join(format!("frame-{i}.png"));
                    let mut capture = Some(path.clone());
                    assert!(unsafe { renderer.draw(&f.app, &mut capture) }.unwrap().presented);
                    assert!(capture.is_none());
                    std::fs::read(path).unwrap()
                }).collect::<Vec<_>>();
            assert!(frames[0] == frames[1], "clipping should produce the same ball-free court");
            assert!(frames[0] != frames[2], "a visible ball should change the frame");
            active.exit();
        });
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    fn late_redraw_does_not_extend_completed_benchmark() {
        use winit::{application::ApplicationHandler, event::WindowEvent};
        run_owned(false, |f, active, id| {
            f.benchmarking = true;
            f.window_event(active, id, WindowEvent::RedrawRequested);
            assert!(!f.benchmark_done);
            std::thread::sleep(std::time::Duration::from_millis(5100));
            f.window_event(active, id, WindowEvent::RedrawRequested);
            assert!(!f.benchmark_done);
            std::thread::sleep(std::time::Duration::from_millis(10100));
            f.window_event(active, id, WindowEvent::RedrawRequested);
            assert!(f.benchmark_done && active.exiting());
            let before = f.benchmark.as_ref().unwrap().report();
            f.window_event(active, id, WindowEvent::RedrawRequested);
            assert!(f.benchmark_done && active.exiting());
            assert!(before == f.benchmark.as_ref().unwrap().report());
        });
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    fn zero_window_extent_skips_draw_until_real_size_returns() {
        use winit::{application::ApplicationHandler, event::WindowEvent};
        run_owned(false, |f, active, id| {
            f.benchmarking = true;
            for (width, height) in [(0, 500), (900, 0)] {
                crate::ash_key_contracts::simulate_empty_extent(width, height);
                f.window_event(active, id, WindowEvent::RedrawRequested);
                assert!(f.benchmark.is_none(), "zero-area redraw must not draw and start sampling");
                assert!(!f.failed && !active.exiting());
            }
            f.window_event(active, id, WindowEvent::RedrawRequested);
            assert!(f.benchmark.is_some());
            active.exit();
        });
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    #[allow(deprecated)]
    fn empty_swapchain_and_zero_extent_can_recover_without_a_stale_capture() {
        assert!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("ASH_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let window = Rc::new(event_loop.create_window(
            winit::window::Window::default_attributes()
                .with_title("Ash private swapchain check")
                .with_inner_size(LogicalSize::new(900., 500.)),
        ).unwrap());
        let app = App::default();
        let mut capture = None;
        unsafe {
            let mut renderer = Renderer::new(window.clone(), false).unwrap();
            let extent = renderer.extent;
            let swap = renderer.swap;
            assert_ne!(swap, vk::SwapchainKHR::null());
            renderer.resize(0, extent.height).unwrap();
            renderer.resize(extent.width, 0).unwrap();
            assert_eq!(renderer.swap, swap);
            renderer.device.device_wait_idle().unwrap();
            renderer.clear_swap();
            let skipped = renderer.draw(&app, &mut capture).unwrap();
            assert!(!skipped.presented && !skipped.resize);
            assert!(capture.is_none());
            let size = window.inner_size();
            renderer.resize(size.width, size.height).unwrap();
            assert!(renderer.draw(&app, &mut capture).unwrap().presented);
        }
    }
}
