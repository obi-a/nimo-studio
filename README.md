# Nimo Studio

Nimo Studio is a native Rust filmmaking CLI named `nimo`. Film projects are portable Markdown-first directories, independent of this software repository.

Implementation proceeds through the milestones in `NIMO_STUDIO_V0.1_IMPLEMENTATION_PLAN.md`. Apache-2.0 licensed.

## Development

The reviewed toolchain and initial MSRV are Rust 1.99.1. Install Rust through rustup, then run:

```sh
cargo build --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p nimo-cli -- --help
```

FFmpeg and ffprobe are external runtime dependencies for rendering. No API key is needed for scaffolding, validation, or synthetic demo renders. Live operations require explicit spending consent; test fixtures never represent live AI footage.
