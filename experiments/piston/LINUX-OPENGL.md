# Experimental Linux OpenGL path

The usual build still uses wgpu's default backend selection. To explicitly
try OpenGL instead, from the repository root:

```sh
cargo run --locked --release --manifest-path experiments/piston/Cargo.toml --features linux-opengl-probe
```

This is an opt-in compatibility path, not an automatic fallback or a driver
installation. It still requires depth-clip control, a BGRA8 sRGB surface
and FIFO presentation. The private validation used Linux ARM64 with
XWayland on an Apple M1 Pro. It does not establish availability on all
Linux systems or change packaging/release policy.
