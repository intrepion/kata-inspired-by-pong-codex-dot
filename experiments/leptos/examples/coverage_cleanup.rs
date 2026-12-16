// Test-only browser entry point. The published client owns its mount for the
// document lifetime; this fixture can drop its mount while the document is live.
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
mod fixture {
    use std::cell::RefCell;

    include!("../src/main.rs");

    thread_local! {
        static UNMOUNT: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
    }

    pub fn mount() {
        let body = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.body())
            .expect("test document body");
        let handle = leptos::mount::mount_to(body, App);
        UNMOUNT.with(|slot| {
            assert!(slot
                .borrow_mut()
                .replace(Box::new(move || drop(handle)))
                .is_none());
        });
    }

    #[wasm_bindgen::prelude::wasm_bindgen]
    pub fn dispose_test_app() {
        UNMOUNT.with(|slot| slot.borrow_mut().take().expect("mounted test app")());
    }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    fixture::mount();
}
