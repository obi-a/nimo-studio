# Implementation status

Source implementation and local verification as of 2026-11-12:

| Milestone | Result |
| --- | --- |
| M0/M1 | Rust workspace, CLI/JSON contracts, parsing, embedded scaffolds, effective configuration, discovery, and previewable legacy migration implemented. |
| M2 | Candidate registration, immutable approvals, voice settings, rights/actor boundaries, and role-specific preflight implemented. Fixture canon remains blocked from paid production. |
| M3 | Real offline FFmpeg demo/review rendering, selected takes, immutable MP4/manifests/timelines, and partial slates implemented and exercised. |
| M4 | Typed OpenRouter discovery/chat/image/speech/video/download/usage contracts, private SigV4 staging, decimal pricing, and HTTP mocks implemented. Live integrations remain unverified. |
| M5 | Typed planner, scene-wide dialogue preservation, bounded production/reservations/retries/QC, durable intents/IDs, resume/cancel, jobs and costs implemented and mock-tested through a real review cut. |
| M6 | REPL and bounded director turns, typed tools, host-owned permissions, proposal diffs/history, and shared production allocations implemented. Mock director production exercises the shared cap. |
| M7 | Documentation, platform CI, draft-release workflow, and dist archives/checksums implemented. Linux x64 builds and extracted-archive smoke passed locally. Remote platform execution, signing, publication, and paid canary remain outstanding. |

Verification completed with Rust 1.99.1, dist 0.34.0, and external FFmpeg/ffprobe:

- `cargo fmt --all -- --check` passed.
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` passed.
- `cargo test --workspace --locked --offline` passed: **42 offline tests**, with FFmpeg required. Provider tests use loopback HTTP mocks and dummy credentials only.
- `cargo build --release --locked --offline -p nimo-cli` passed.
- `scripts/smoke.py` passed against both the optimized binary and the extracted Linux archive. Archive runtime PATH contained no cargo/rustc, and Rust-specific homes were unset.
- `dist build --artifacts=local --target=x86_64-unknown-linux-gnu` produced a SHA-256-verified archive in `target/distrib/`.
- A retained fixture review in `target/acceptance-demo/` probes as 1920×1080 H.264/AAC, approximately six seconds. Its visible TEST FIXTURE label and manifests identify its synthetic provenance.

No real API requests or credits were used. OpenRouter generation/billing, S3 staging, actual voice fidelity, and live platform-specific media behavior require the opt-in canary. Live controlled speech, voice cloning, and paid vision QC remain blocked where capability/cost bounds cannot be verified; lip sync is always unverified. Unsupported content redirects are rejected.

Synthetic ZIP tests cover migration, byte-preserved prose/artifacts, candidate references, missing voices, and zero-spend preflight. The original private Hidden City ZIP was unavailable, so its compatibility has not been established. macOS and Windows workflows are supplied but were not executed from this Linux workspace. Release archives are unsigned and have not been published.

Review fixes verified locally on 2026-11-14: native Windows separators are accepted with traversal/root guards retained; replanning preserves director-approved selections; dry-run/resume combinations stop before recovery; successful retries complete without deleting failed-attempt history or accounting. Six regression tests were added, including platform-specific path cases. All **48 offline tests**, formatting, and Clippy pass on Linux. The existing GitHub matrix runs the path and production regressions on Windows and macOS; paid provider integrations remain unverified.
