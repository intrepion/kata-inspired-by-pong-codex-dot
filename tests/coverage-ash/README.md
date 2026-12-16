# Ash software Vulkan coverage

This report exercises the authored Linux code on a private X11 display with a
specified software Vulkan ICD. Ordinary binaries run controls, replay, and the
callback timer. Separate test binaries exercise partial initialization,
unsupported surface capabilities, and frame recovery. The injected statuses are
controlled test inputs, not claims of observed driver or hardware failures.

The initialization fixture stops immediately after each selected successful
resource acquisition. The acquire-error fixture never acquires an image or
signals its semaphore, and the present-status fixture calls the real presentation
first. Capability fixtures remove support rather than request capabilities that
the driver does not offer. Recovery checks use genuine resize, draw, and present
operations. The frontend tests check both recovery and exit on fatal errors, and
verify that a stale swapchain cannot skip the final replay frame or sample an
unpresented benchmark frame.

All fixture inputs are compiled out of ordinary builds, and only fixture code
is omitted from the authored counters. This Linux measurement does not verify
Windows graphics drivers or the macOS Metal surface.
