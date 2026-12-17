# Nimo Studio v0.1

Native `nimo` CLI with portable film projects, embedded scaffolds, legacy migration, reference/voice approvals, local FFmpeg assembly, provider-neutral OpenRouter contracts, bounded production ledgers, recoverable video jobs, and a typed director agent.

### Video submission and recovery, 2026-12-17

OpenRouter video submissions now have a five-minute request deadline. Nimo holds the full reservation for an uncertain purchase and continues other shots already covered by the approved plan. A missing job ID no longer prevents recovery of later acknowledged jobs. The CLI lists uncertain and completed shots and retains a nonzero exit status when an outcome remains unknown. Formatting, Clippy with warnings denied and 89 offline tests passed.

Submission diagnostics, 2026-11-25: transport flags and elapsed time now survive private-error redaction; failed video jobs retain `error_context`, and CLI failures preserve the provider context. A validated generation header is retained only as diagnostic evidence. HTTP 520 uncertainty now propagates to the run status. No paid retry, reservation release or automatic job attachment was added. Formatting, Clippy with warnings denied and **81 offline tests** pass. The manual scene attempt remains partial after two completed clips and three submissions without recoverable job IDs; see [implementation status](IMPLEMENTATION_STATUS.md).

Native scene-review increment, 2026-11-25: explicit `--experimental-native-audio` supports provider-generated voices and ambience while custom voices are deferred. Canonical dialogue, visual approvals, timing, privacy and capped spending remain enforced; normal controlled-voice production remains strict. Identical image bytes under multiple roles are sent once in reference mode, with all roles preserved in provenance. Formatting, Clippy and 79 offline tests pass. The ten-shot acceptance scene quotes successfully; its full-scene purchase still requires a new explicit budget authorization.

First live canary, 2026-11-24: one capped Wan 3.0 attempt established inline-reference acceptance, real video download/decode and aggregate reported billing (USD 0.72 under USD 1.20). Creative acceptance failed because the video added other scene shots and returned audio despite a silent request. The source output is retained. Shot-only prompts now exclude the full scene's action sequence, and review renders omit embedded provider audio when the take explicitly disabled it. These corrections do not certify the provider's audio control or approve a creative result. See [canary findings](live-canary.md#first-manual-run--2026-11-24).

Video adapter increment, 2026-11-24: current explicit output-second pricing and input-image fees, conservative endpoint checks, sourced reference capacity for an exact reviewed Wan 3.0 revision, and inline local images for video frames/references without S3. Preflight bounds image/JSON sizes and model image constraints before spending. Unknown units/capabilities, privacy restrictions, approvals, and duplicate-purchase protections remain enforced. The [compatibility note](providers.md#video-catalog-compatibility--checked-2026-11-24) records sources and limits. Live generation and billing acceptance remain pending.

This adapter increment passes 76 offline tests with FFmpeg required, formatting, Clippy with warnings denied, and the optimized executable smoke. The separate acceptance film passes strict validation and its opening-shot dry-run returns ready using inline references. Only its ignored model metadata cache was refreshed; source and approved media remain unchanged. No paid generation was performed.

Local production increment, 2026-11-15: configurable mounted media roots, inline image delivery with optional explicit S3, versioned external voice imports, approved recorded performances, budgeted visual/shot-frame candidates with recovery, explicit generation/editorial durations, and immutable human take reviews. The director can generate one host-granted reference candidate within its shared cap. See [local workflow](local-production.md). Live non-S3 video and speech-provider acceptance remain pending; no paid canary has been run.

This increment passes 67 offline tests with real FFmpeg, formatting, Clippy with warnings denied, an optimized Linux build and executable smoke. The local film passes strict read-only validation and its files were preserved. These checks do not establish live provider compatibility.

Review fixes on 2026-11-14:

- Native Windows path separators are accepted while traversal, rooted paths, and escaping symlinks remain rejected.
- Replanning checks the canonical selection manifest under the take-selection lock and preserves shots with director-approved takes.
- Dry-run/resume combinations are rejected before provider access or recovery writes.
- Successful video retries can complete a run; failed QC attempts and their costs remain in the audit history. Unresolved jobs and exhausted retries still leave a partial run.

Verified locally: 42 offline tests, formatting, Clippy, optimized build, and executable smoke tests passed. The extracted Linux x64 dist archive also passed the smoke flow with no Rust toolchain on PATH; its SHA-256 checksum was checked. The original fictional demo scaffolds offline and produces real, decodable review MP4s with explicit fixture provenance. Provider requests are exercised against mocks. Budget, permission, migration, dialogue coverage, parsing, rendering, and resume checks are included in the test suite.

Not live-verified: OpenRouter generation, private S3 staging, voice fidelity, and model-specific billing/capability contracts. Unsupported or ambiguous capabilities/pricing fail closed. Live controlled speech remains gated on verified endpoint cost bounds; its adapter and deterministic assembly are mock-tested. Voice cloning, paid vision QC, external content redirects, and dedicated lip-sync adapters are not advertised as working. Experimental native audio does not guarantee actor voice identity or exact words.

The original private Hidden City ZIP was unavailable. Synthetic fixtures cover the documented legacy structure; original-archive compatibility requires a private validation run.

Platform workflows and a locally verified unsigned/checksummed Linux x64 archive are supplied. macOS and Windows jobs have not been run from this workspace. Public release publication, signing/notarization, and the paid canary require their separate release steps. No API credits were spent during development or automated tests.
