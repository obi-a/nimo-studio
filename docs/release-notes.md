# Nimo Studio v0.1

Native `nimo` CLI with portable film projects, embedded scaffolds, legacy migration, reference/voice approvals, local FFmpeg assembly, provider-neutral OpenRouter contracts, bounded production ledgers, recoverable video jobs, and a typed director agent.

Review fixes on 2026-11-14:

- Native Windows path separators are accepted while traversal, rooted paths, and escaping symlinks remain rejected.
- Replanning checks the canonical selection manifest under the take-selection lock and preserves shots with director-approved takes.
- Dry-run/resume combinations are rejected before provider access or recovery writes.
- Successful video retries can complete a run; failed QC attempts and their costs remain in the audit history. Unresolved jobs and exhausted retries still leave a partial run.

Verified locally: 42 offline tests, formatting, Clippy, optimized build, and executable smoke tests passed. The extracted Linux x64 dist archive also passed the smoke flow with no Rust toolchain on PATH; its SHA-256 checksum was checked. The original fictional demo scaffolds offline and produces real, decodable review MP4s with explicit fixture provenance. Provider requests are exercised against mocks. Budget, permission, migration, dialogue coverage, parsing, rendering, and resume checks are included in the test suite.

Not live-verified: OpenRouter generation, private S3 staging, voice fidelity, and model-specific billing/capability contracts. Unsupported or ambiguous capabilities/pricing fail closed. Live controlled speech remains gated on verified endpoint cost bounds; its adapter and deterministic assembly are mock-tested. Voice cloning, paid vision QC, external content redirects, and dedicated lip-sync adapters are not advertised as working. Experimental native audio does not guarantee actor voice identity or exact words.

The original private Hidden City ZIP was unavailable. Synthetic fixtures cover the documented legacy structure; original-archive compatibility requires a private validation run.

Platform workflows and a locally verified unsigned/checksummed Linux x64 archive are supplied. macOS and Windows jobs have not been run from this workspace. Public release publication, signing/notarization, and the paid canary require their separate release steps. No API credits were spent during development or automated tests.
