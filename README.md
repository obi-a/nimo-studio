# Nimo Studio

Nimo Studio is a native Rust filmmaking CLI named `nimo`. Film projects are portable Markdown-first directories, independent of this software repository.

It scaffolds and validates film projects, manages reference/voice approvals, plans and tracks bounded production jobs, and assembles real review MP4s with FFmpeg. A typed director agent can inspect, propose edits, and invoke explicitly authorized production. Apache-2.0 licensed.

## Build and try it

The reviewed toolchain and MSRV are Rust **1.99.1**, pinned in `rust-toolchain.toml`.

```sh
cargo build --release --locked -p nimo-cli
./target/release/nimo --help
```

Place the resulting `nimo` binary (`nimo.exe` on Windows) on PATH. FFmpeg and ffprobe must be installed separately for rendering; `nimo doctor` checks availability. Alternatively set `NIMO_FFMPEG` and `NIMO_FFPROBE` to executable paths.

With `nimo` on PATH, this flow is entirely local and needs no API key:

```sh
nimo new demo-movie --template demo --git
cd demo-movie
nimo project validate --strict
nimo scene list
nimo refs show SC001
nimo scene produce SC001 --dry-run --budget-usd 25
nimo demo render SC001
nimo scene render SC001
nimo status
```

The original demo produces visibly synthetic fixture clips and versioned, probeable `scenes/SC001-a-light-across-the-harbor/compiled/review-vNNN.mp4` files. Its candidate references intentionally block live canon production. A dry-run performs no writes, refreshes, or paid requests.

## Paid production

Configure `OPENROUTER_API_KEY` in the environment, discover current models, and approve real, rights-cleared references and voices. Media storage defaults to the local filesystem, with configurable mounted-drive storage. Approved local images can be sent inline for image and compatible video generation; S3 delivery is optional. Refresh the chosen video's endpoint bounds before an offline quote. Follow [provider setup and compatibility limits](docs/providers.md), the [local production workflow](docs/local-production.md), and the [manual canary procedure](docs/live-canary.md).

Interactive `nimo scene produce SCENE_ID --budget-usd CAP` shows its quote and requests explicit capped consent. Scripts also require `--approve-spend`. Planning and director inference count toward their explicit budgets; `--yes` never approves spending or canon. Unknown pricing/capabilities block requests. Interrupted acknowledged jobs resume using saved IDs without another purchase.

Live OpenRouter generation, S3 staging, model billing, and voice fidelity have **not** been verified with paid requests. Import and approve externally prepared voice IDs, samples, and exact recorded performances. Approved performances can be assembled locally without synthesis; live speech synthesis remains blocked until its endpoint pricing/voice bounds are verified. Lip sync is always `not_verified`. A submitted request is not a completed scene. See [release notes](docs/release-notes.md) for the current limits.

## Documentation and verification

- [CLI reference](docs/cli-reference.md), [project format](docs/project-format-v0.1.md)
- [Director permissions](docs/agents-and-permissions.md), [costs and recovery](docs/costs-and-recovery.md)
- [Troubleshooting](docs/troubleshooting.md), [release archives and platform checks](docs/release.md)
- [Implementation status](docs/IMPLEMENTATION_STATUS.md), [original specification](NIMO_STUDIO_V0.1_IMPLEMENTATION_PLAN.md)
- [Live production implementation plan](docs/LIVE_PRODUCTION_PLAN.md) — next milestones for local media with optional S3 delivery, imported provider-created or recorded voices, generated visual references, verified provider jobs, and a real scene review cut.

Automated tests are offline and never use real provider credentials. Run:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
NIMO_REQUIRE_FFMPEG=1 cargo test --workspace --locked
python3 scripts/smoke.py target/release/nimo
```

`dist` produces checksummed archives with the executable, license, README, and documentation. Templates are embedded. Cross-platform CI and draft-release automation are provided; signing, public publication, and the opt-in paid canary remain release steps. The proprietary Hidden City archive was not supplied; synthetic ZIP tests cover the documented legacy structure and approval blockers.
