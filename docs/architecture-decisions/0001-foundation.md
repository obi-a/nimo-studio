# Foundation decisions

- Apache-2.0 for Nimo source; film projects and their assets retain their own rights.
- Rust 1.99.1 is pinned and is the initial MSRV; dependencies are locked.
- Seven service crates share typed core values. The CLI and director agent use the same services.
- `serde-saphyr` parses YAML. Markdown bodies are preserved exactly; unknown metadata survives serialization.
- USD enforcement uses integer micros. JSON exposes decimal strings.
- Dry-runs are offline and write nothing, including logs and caches.
- Strict validation warnings exit 2. Missing projects exit 3. Legacy markers exit 2 with migration guidance.
- A synthetic ZIP validates the documented legacy format. Compatibility with the proprietary Hidden City archive requires a separate private check.
- FFmpeg/ffprobe are external dependencies; bundled binaries require a separate license review.
- Templates are embedded. Tests compare an explicit path/hash snapshot; regenerate with `cargo run -p nimo-core --example template_snapshot` after intentional template changes.
