# Nimo source contributors

This repository builds the generic Rust `nimo` executable. Film projects are separate repositories.
Follow NIMO_STUDIO_V0.1_IMPLEMENTATION_PLAN.md and docs/architecture-decisions.
Keep tests offline: never use a real provider credential or issue chargeable requests in automated tests.
Never weaken reference, voice, privacy, spending, or director-approval gates to make a test pass.
Preserve Markdown prose, approved artifacts, and existing renders. Synthetic output must carry fixture provenance.
Run cargo fmt --all -- --check, cargo clippy --workspace --all-targets -- -D warnings, and cargo test --workspace.
Report any external integration that has not been verified; a submitted job is not a completed film.
