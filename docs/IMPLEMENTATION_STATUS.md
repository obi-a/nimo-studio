# Implementation status

Current work is tracked in the [live production implementation plan](LIVE_PRODUCTION_PLAN.md). Local storage, external voice/performance import, candidate generation and review increments are implemented. Manual live video attempts have verified inline reference delivery, authenticated downloads, decoding and provider-reported cost reconciliation; creative acceptance and complete-film milestones remain pending. Voice prompting and design remain external to Nimo. Local filesystem storage is the default, with mounted roots. Inline image/video delivery and current video pricing/reference normalization operate under the [documented compatibility limits](providers.md#video-catalog-compatibility--checked-2026-11-24).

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

Implementation increment on 2026-11-15:

- Versioned external voice imports decode audio fully and retain rights, hashes, archival samples and assignment history. Exact scripted performances have separate immutable review records and can be assembled locally without synthesis. Script/voice/media changes invalidate reuse.
- Local retention supports validated configured media roots on mounted drives, legacy paths, capacity checks and streamed atomic downloads. Delivery defaults to local inline image bytes; S3 is explicitly selected, with compatibility for deliberate legacy bucket configuration. No automatic cloud synchronization was added.
- Typed image generation uses conservative endpoint image-unit bounds, approved source hashes, explicit caps, durable intents, candidate provenance, costs and idempotent recovery of received bytes. Shot-frame generation includes visual masters and direction. Agent generation requires a separate entity grant and shares its parent cap.
- Explicit provider durations preserve source editorial timing. Controlled dialogue is validated and never cut to fit. Human review findings are immutable and separate from technical QC, provisional selection and rendering; failed dialogue reviews cannot yield a complete cut.
- Doctor reports advertised codecs, local storage readiness, catalog presence and unverified live integration without uploading inputs.

The toolchain and FFmpeg were already installed outside PATH; this increment located and used them. Live video transport without S3, ambiguous video billing, live speech pricing and private voice compatibility remain blockers. No live API requests, purchases, film approvals or production-media changes were made during implementation. The local acceptance film remains separate from application sources and automated fixtures.

Linux verification for this increment: formatting and Clippy with warnings denied passed; all **67 offline tests** passed with FFmpeg required and provider credentials removed. Local HTTP mocks needed loopback-port permission outside the restricted sandbox. The optimized CLI build and `scripts/smoke.py` passed, including actual decoded fixture/review MP4s. Strict read-only validation of the local acceptance film passed with no diagnostics; all 68 existing files retained identical hashes. Doctor found usable FFmpeg/ffprobe and advertised H.264/AAC encoders, local media available, no provider credentials and no model caches. No live integration or complete production film is claimed.

Video adapter increment on 2026-11-24:

- Current explicit video-second SKUs and per-input-image fees use decimal bounds, conservative option maxima and upward rounding. Unknown/mixed billing families and ambiguous endpoint bounds remain blocked. A selected video model requires matching evidence for a single published endpoint; offline quotes use the cached evidence.
- OpenRouter video discovery records its documented inline data-URL contract. Reference capacity comes from explicit metadata or the exact reviewed Wan 3.0 revision, with source URLs and restrictions included in the quote snapshot. Unknown models/revisions do not inherit a reference limit.
- Selected approved local image bytes can condition video through reference or frame mode without S3. Preflight checks hashes, MIME, model constraints and bounded image/JSON sizes before spending. HTTP mocks verify exact transmitted bytes; fixture production verifies input-image accounting, privacy/spend gates, provenance without inline bytes, and resume without another purchase.
- Formatting, Clippy with warnings denied, and all **76 offline tests** passed, with FFmpeg required and real provider credentials removed. The optimized executable smoke passed. A read-only metadata refresh and dry-run of the separate acceptance film's six-second 1080p opening shot returned ready with two approved reference inputs and a point-in-time maximum of USD 1.20 for one attempt. This is a quote, not spending authorization or a billing guarantee established by a live job.
- Strict film validation passed. The only changed film file was its ignored video-model cache; every existing noncache file retained its hash. No film approvals, screenplay, voices, takes or renders were changed. Paid generation, actual input consumption, downloads and billing still require the separately authorized canary; S3 and speech-provider acceptance also remain unverified.

First manual live canary on 2026-11-24:

- One explicitly capped USD 1.20 production attempt accepted two approved local reference images inline, returned a provider job identity, downloaded and decoded real six-second 1080p H.264 video, and reconciled OpenRouter's USD 0.72 report. No additional purchase was submitted. A film-local canary JSON retains the IDs, hashes, input/delivery settings, format and billing evidence without secrets or inline payloads.
- Creative acceptance failed: the output cut into unrelated cockpit action and takeoff, and contained non-silent AAC audio despite `generate_audio=false`. A valid file and a reconciled charge do not establish a usable shot, voice approval, or a completed scene. The original take and its provisional status remain preserved for director review.
- The prompt builder now supplies only the requested shot's action/dialogue, cast, location and relevant canon/style context, with explicit continuous-shot scope. It no longer sends the full scene's prose and camera sequence to every shot. Review rendering excludes provider audio when native audio was explicitly disabled; requested experimental audio and legacy takes retain their behavior. Offline regressions cover both corrections. Future live purchases still require fresh capped consent.
- The canary-driven corrections pass formatting, Clippy with warnings denied and all **78 offline tests**, including an audible fixture that proves disabled native audio is muted in new renders while explicitly requested experimental audio remains audible. Automated tests use dummy providers and no real credentials.

Native-audio scene-review increment on 2026-11-25:

- Explicit provider-native review can proceed with provider-generated voices and ambience while custom voices are deferred. It remains separate from normal controlled-voice production, does not alter voice files or approvals, and retains visual, canonical-dialogue, timing, privacy and spending gates. The choice is included in the quote and must not be inferred as a fallback from missing custom voices.
- Identical image bytes registered under multiple roles are transmitted once in reference mode, with every role preserved in provenance. Quotes, capacity checks and payload checks use the same transmitted input set. Frame positions remain distinct. This resolves oversized duplicate-cockpit payloads without weakening the 16 MiB request limit.
- The separate acceptance scene dry-runs as ten 1080p shots totaling 74 seconds, with native audio and a point-in-time conservative maximum of USD 14.80 for one attempt per shot. Whole-scene spending is still awaiting a new explicit cap; the earlier USD 0.72 take remains preserved. This is an exploratory native-audio review route, not controlled custom-voice certification.
- Formatting, Clippy with warnings denied and all **79 offline tests** pass. Regression coverage proves that explicit native review retains dialogue/reference/spend validation, uses no custom voice assignment, preserves voice files, and never silently enables itself for normal production. The actual ten-shot quote passes with duplicate image roles retained in provenance and unique bytes used for capacity, payload and fee calculations.

Manual native-audio scene attempt on 2026-11-25:

- The director explicitly authorized the USD 14.80 additional cap and one attempt per shot. Two production clips downloaded and passed structural QC, with native audio retained and USD 1.92 in provider-reported costs reconciled. Spoken wording, voice identity, lip sync and creative continuity remain unverified by human listening review.
- Two other submissions returned no remote identity: one HTTP 520 and one connection failure. Their full USD 2.20 reservations remain held. New submissions stopped; neither request was purchased again. The documented API has no safe collection lookup available to this integration (a read-only collection request returned 404), so account-side job identification is needed for recovery. Resuming an acknowledged job successfully downloaded the existing purchase without resubmission.
- A playable partial review contains two production shots and eight visibly marked missing-shot slates. Its manifest marks it partial and synthetic because of those slates; it is not a completed scene. All 113 source/canon/reference/voice files checked against the pre-run baseline retained identical hashes, and the earlier production take was preserved. No code changed during this manual run, and automated tests did not use real provider credentials.

Recovery follow-up on 2026-11-25:

- The director supplied the failed request's generation ID. Authenticated job and generation lookups both returned 404; account usage matched the known downloaded clips. The director found no finish reason and no other failed entry in Logs. These observations do not establish zero billing, so the existing reservations were retained. No repeat purchase was made for either unresolved shot.
- One previously unsubmitted shot was attempted under the original authorization after exact-plan, source-hash, aggregate-cap and read-only connectivity checks. Its response was lost after approximately 120 seconds without a job ID; the old client discarded the transport cause. Further submissions stopped. There are now two completed clips with USD 1.92 reported, three unresolved reservations totaling USD 4.60, and five unsubmitted shots. The prior USD 0.72 canary remains separate. The original partial review and 113 source hashes are preserved; the new findings are film-local.
- The adapter now records safe timeout/connect/request/body/decode flags and elapsed milliseconds, retaining a bounded identifier-only generation header when present. Video jobs persist the provider error context; the CLI no longer discards it. A reported header ID does not become an acknowledged job ID, and HTTP server uncertainty propagates to the run state. Reservations, approval gates and the prohibition on blind paid retries remain enforced.
- Formatting, Clippy with warnings denied and **81 offline tests** pass. New regressions verify diagnostic privacy, one submission on HTTP 520/connection failure, durable diagnostics, legacy job-record compatibility, full unknown-cost reservations, and resume without another purchase. These diagnostic changes have not been exercised by another live purchase and cannot reconstruct previously discarded response details.

### Scene recovery check on 2026-12-17

- The original catalog passed offline preflight. With freshly discovered Wan 3.0 prices, all ten shots initially failed because discovery now includes input video duration charges. The [pricing adapter](providers.md#video-catalog-compatibility--checked-2026-11-24) validates those rates for the reviewed revision and counts zero input clip seconds for text and still images. The submission path rejects audio and video references before sending a request.
- An isolated dry run with the new catalog passed all ten shots with the same USD 14.80 maximum. The five unsent shots passed individually with a combined USD 7.00 maximum. Catalog metadata changed, so a new quote has a different hash. No new paid submission, replacement, approval or reservation release occurred.
- Resume now reports the affected shot and persists the run as `submission_uncertain` when it encounters a missing remote ID after selecting an earlier take. Recovery on a copy of the original run preserved every job and ledger entry. Both downloaded takes and the existing partial review passed decoding. The provider cause of the three missing acknowledgments remains unverified.
- Formatting, Clippy with warnings denied, **83 offline tests** with FFmpeg required and the optimized CLI build passed. New tests cover the input duration rates, rejection of unpriced media, and recovery of a batch with a missing job ID. Live submission after these changes remains unverified.

### Video submission and scene review on 2026-12-17

- The OpenRouter video submission deadline increased from two to five minutes. An ambiguous submission consumes its attempt and keeps the full reservation. Other authorized shots can proceed. Resume can recover subsequent acknowledged jobs. The CLI reports all uncertain shots and exits with an error while any remain unresolved.
- Formatting, Clippy with warnings denied and **89 offline tests** passed. Offline providers exercised lost acknowledgements, continued scheduling, recovery and hard stops. The live runs received valid job IDs, so they did not reproduce the original failures or establish their cause.
- Five previously unsent shots and three explicitly authorized replacements completed in separate manual runs. The ten-shot review passed a full video and audio decode at 1080p with a 74-second timeline, 1,776 frames and no placeholder shots. The original uncertain submissions remain reserved. Native voice identity, lip sync and creative continuity still require director review.
