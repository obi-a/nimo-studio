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

## Native editing and filmmaking agents

Inspect local footage and create a non-destructive edit with `nimo media`, `nimo edit` and `nimo film`. Native operations include precise cuts, independent dialogue/picture timing, reaction shots, reframing, basic color matching, sound mixing, transitions and timed text. Edits and film reviews publish new immutable versions. `nimo doctor --json` advertises the editorial capabilities. [Native editing workflow and plan formats](docs/editorial.md)

The portable `nimo-filmmaker` skill is developed in a separate companion repository. It supplies filmmaking guidance from story development through finishing and uses Nimo's JSON CLI from Codex, Claude Code, OpenCode or another compatible harness. Generated-footage editing is a core focus. See that package's README for installation and evaluation.

## Spatial continuity

Define a reusable set layout in `spatial.yaml` next to a project's `location.md`. Each camera view can pin approved references and describe where characters and landmarks belong. With a layout in place, `nimo scene spatial SCENE_ID` shows the resolved views. Add `--check` to compare visible landmarks in selected takes against a pinned reference using local FFmpeg. The check helps flag drift for director review. [Set layout format and examples](docs/project-format-v0.1.md#spatial-continuity)

## Headless voice casting

Ask the director to generate original character auditions with `--allow-voice CHARACTER_ID`, or use `nimo voice generate` directly. Listen to a local WAV, approve a voice, then audition expressive readings on the scene timeline before purchasing video. The ElevenLabs adapter requires account-specific rate ceilings and has been tested offline. [Setup, direction and review](docs/voices.md)

## Paid production

Set `OPENROUTER_API_KEY` in the environment, or keep it in a private credential file outside your film repository and select that file:

```sh
nimo auth env-file set ~/.config/nimo/credentials.env
nimo auth status
```

For one invocation, use `nimo --env-file PATH doctor`. Existing shell variables win. Nimo never searches for `.env` files automatically; direnv can still load explicitly authorized files into your shell. [Credential-file setup, fish examples, and precedence](docs/credentials.md)

Discover current models and approve rights-cleared references and any voices required for controlled dialogue. Nimo stores media locally by default and supports a configured mounted drive. Approved images can be sent inline to compatible image and video endpoints, with S3 available as an optional delivery route. Refresh the chosen video model's endpoint bounds before an offline quote. [Provider setup](docs/providers.md) · [Local production workflow](docs/local-production.md)

Interactive `nimo scene produce SCENE_ID --budget-usd CAP` shows its quote and requests explicit capped consent. Scripts also require `--approve-spend`. Planning and director inference count toward their explicit budgets; `--yes` never approves spending or canon. Unknown pricing/capabilities block requests. Interrupted acknowledged jobs resume using saved IDs without another purchase.

Manual OpenRouter runs verified inline image delivery, video download and decode, and reconciliation of provider-reported costs for the tested video model. Live S3 staging and controlled speech synthesis remain unverified. You can assemble approved recorded performances locally or use `--experimental-native-audio` for a review with provider-generated voices. Native voice fidelity, lip sync, and the effect of spatial constraints on live generation still require verification. [Manual canary findings](docs/live-canary.md#first-manual-run--2026-11-24) · [Implementation status](docs/IMPLEMENTATION_STATUS.md)

## Documentation and verification

- [CLI reference](docs/cli-reference.md), [project format](docs/project-format-v0.1.md)
- [Credentials and environment files](docs/credentials.md)
- [Native editing, inspection and film assembly](docs/editorial.md)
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
