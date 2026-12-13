# Pong patch for piston_window 0.148.0

Upstream: [piston_window 0.148.0 on crates.io](https://crates.io/crates/piston_window/0.148.0)

Registry package SHA-256: `55f9d9adc97ce992db4a4e2415fd4e7c6525272dfc2b3e6f7fad850c7d37564a`

The upstream MIT license is retained in `LICENSE`. Only the normalized
Fira’s notice in `assets/LICENSE` is retained; the full license text embedded
in the unmodified Hack font is copied to `assets/Hack-NOTICE.txt`. Upstream
Travis CI files and an encrypted deploy-key artifact are omitted; they
are not build inputs.
`Cargo.toml` and `src/pistonwindow.rs` differ from the registry archive.
The added feature supplies the actual window display handle to wgpu and
selects its OpenGL backend, only on Linux and only when opted in.
The non-opt-in path still constructs the same default wgpu instance.
