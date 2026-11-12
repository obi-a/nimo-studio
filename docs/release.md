# Build and release

The toolchain and MSRV are Rust 1.99.1. FFmpeg and ffprobe are external dependencies; no FFmpeg binary is bundled. Nimo never installs software from inside the director agent.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
NIMO_REQUIRE_FFMPEG=1 cargo test --workspace --locked
cargo build --release --locked -p nimo-cli
python3 scripts/smoke.py target/release/nimo
```

Install the official `dist` 0.34.0 release tool, then:

```sh
dist plan
dist build --artifacts=local --target=x86_64-unknown-linux-gnu
```

`dist-workspace.toml` selects the CLI, four initial platform targets, and SHA-256 checksums. Dist 0.34 writes archives and its manifest into `target/distrib/`. Archives contain the native executable, README, license, documentation, original specification, and CLI JSON schema. Templates are embedded, so no checkout is needed at runtime. Generate shell completions with `nimo completions bash`, `zsh`, `fish`, `powershell`, or `elvish`.

CI installs FFmpeg and requires actual render/probe tests on Linux, macOS, and Windows. The release workflow builds Linux x64, macOS ARM64/x64, and Windows x64 archives. A manually dispatched workflow uploads reviewable artifacts. A version tag additionally creates a **draft** GitHub release; it does not publish a public release automatically.

Before public publication, inspect the generated files, verify checksums, test extraction/run on clean target machines, complete the opt-in live canary, and record the actual results. The initial workflow does not claim code signing or notarization. Configure signing identities/certificates before advertising signed artifacts. Homebrew, WinGet, self-update, and FFmpeg bundling remain deferred.

There is no configured remote repository in the initial workspace. Push and release publication are deliberate maintainer actions, outside normal film-production commands.

Local acceptance: the Linux x64 archive passed checksum verification, extraction, and `scripts/smoke.py` with no Rust toolchain on PATH. This is a host-runtime check, not certification of every Linux distribution. GNU Linux builds require compatible glibc/libgcc; build on the oldest supported runner before advertising broader compatibility. macOS/Windows execution and signing have not been verified locally.

The workflow's runner labels were checked against [GitHub's current runner documentation](https://docs.github.com/en/actions/how-tos/write-workflows/choose-where-workflows-run/choose-the-runner-for-a-job). The release tool is pinned to the official [dist 0.34.0 release](https://github.com/axodotdev/cargo-dist/releases/tag/v0.34.0).
