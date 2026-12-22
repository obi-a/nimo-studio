# Nimo live production implementation plan

**Voice workflow update.** [Decision 0004](architecture-decisions/0004-headless-voices.md) supersedes the external-only scope in this historical plan. [Headless casting](voices.md) adds design auditions, direct synthesis and scene-level performance review. Live acceptance remains pending.


Status: implementation in progress; local CLI increments and manual inline-video download/billing checks are verified. Creative acceptance and complete-scene delivery remain pending. The authorized native-audio scene attempt stopped with two completed shots and two uncertain submissions; see [implementation status](IMPLEMENTATION_STATUS.md).

## Progress as of 2026-11-24

| Phase | Implemented increment | Remaining acceptance |
| --- | --- | --- |
| P0 | Located the existing pinned toolchain and FFmpeg outside PATH; rebuilt and exercised real media. Doctor reports codecs, cache presence, local drive readiness and unverified integrations. | Platform-specific runtime and release checks. |
| P1 | Local/mounted storage; explicit delivery selection; inline image/video data URLs with preflight limits; current video-second/image pricing; endpoint and reviewed reference-capacity evidence in offline quote caches. | Paid non-S3 video acceptance and actual billing; unsupported model/endpoint bounds; speech and account-specific capabilities. |
| P2 | Validated external voice import, immutable approval/assignment history, archival samples distinct from cloning references; exact recorded performance import/review/use. | Live compatible voice-ID/reference-conditioned synthesis, provider-specific identity validation and listening acceptance. |
| P3 | Budgeted reference and shot-frame generation, approved input hashes, durable intents/accounting, candidate registration, pending/inspect/recover commands; one explicitly granted agent candidate within the shared cap. | Real coherent-reference and video-conditioning acceptance. |
| P4 | Explicit generation duration and editorial tail trim; native speech trimming blocked; recorded WAV/MP3 assembly; script/timing validation; immutable human take-review findings distinct from technical QC and selection. Existing production recovery retained. | Live continuity/dialogue acceptance and cross-platform behavior. |
| P5/P6 | One separately capped silent test accepted inline references, downloaded/probed real video and reconciled USD 0.72. Creative output failed due to extra shots and unexpected audio. Shot-only prompts and explicit review-audio handling correct the observed implementation issues. | Freshly authorized creative retry; director acceptance, dialogue/performance milestones and a complete scene. |

See [local production commands](local-production.md) for the implemented workflow and [implementation status](IMPLEMENTATION_STATUS.md) for verification evidence. This table records partial progress; the exit criteria below still govern completion.

This continues [the v0.1 implementation specification](../NIMO_STUDIO_V0.1_IMPLEMENTATION_PLAN.md) and [the architecture decisions](architecture-decisions/). The next product milestone is a real review video produced through the `nimo` CLI using character voices prepared outside Nimo. Voice assets may come from any voice provider or from real recordings. Voice prompting, design, and creating or training a new provider voice remain outside Nimo's scope.

## Outcome and scope

Build the generic executable until a director can prepare visual references, import externally chosen voice assets, approve inputs, preview a bounded production plan, generate and resume takes, review results, and render a playable scene from a portable film project.

The voice workflow is: choose or record a voice externally, export a clean audio sample and retain any applicable provider voice ID, import it into a character's project library, review and approve that assignment, then use it through a supported dialogue backend. A particular provider, a synthetic voice, or a reference recording is not mandatory for every route. A reference sample alone does not establish that an arbitrary provider can reproduce the voice.

Local filesystem storage is the default and a first-class option. S3 is optional. Storing media and delivering inputs to a generation provider are separate responsibilities: implement a verified direct path from local files using an endpoint's supported inline or native-upload mechanism, with explicit S3 delivery as an alternative. See [the storage and input delivery decision](architecture-decisions/0003-media-storage-and-input-delivery.md).

Treat local media as a core filmmaking workflow: support projects and media on local or mounted drives, offline browsing/validation/rendering, and large files without mandatory cloud copies. Transfer only the approved inputs required for a selected remote job. Do not add automatic full-library upload or sync.

The acceptance project is The Hidden City, SC001: ten existing shots with a 74-second editorial target and four canonical dialogue turns. It is a separate film project even though it currently sits at `the-hidden-city/` inside this checkout. Use `--project` explicitly. Do not put its script, images, names, or approvals into application code, embedded templates, public test fixtures, or source commits. Do not move or initialize its repository as part of this plan.

The first live check can be a silent visual test using local reference files without S3. The first dialogue milestone is a completed SC001-SH006. The full-scene milestone follows only after that path works. A submitted job, test slate, mock run, or partial render does not satisfy the dialogue or full-scene milestones. A genuine silent visual test is an intermediate result and leaves the dialogue scene incomplete. A technically complete review cut remains distinct from a director-approved final film.

## What exists and what needs work

| Area | Existing implementation | Remaining work |
| --- | --- | --- |
| Project and approvals | Typed parsing, pending inspection, reference hashes, immutable approvals, versioned voice imports/history, take selection/review | Real director decisions for the acceptance film |
| Reference generation | Typed budgeted reference/shot-frame generation, candidate provenance, accounting and local recovery; guarded agent tool | Live input consumption and visual fidelity |
| Voices | External ID/sample import and review; recorded-performance approval/use; typed TTS adapter; experimental video audio | Provider-specific ID/reference-audio support, verified speech pricing and format support |
| Production | Quotes, reservations, jobs/recovery, QC, explicit generation/editorial durations, provisional selections | A live compatible model/provider and verified billing |
| Media storage and delivery | Local/mounted media roots, typed inline image and explicit S3 delivery, authenticated streaming downloads | Verified non-S3 video delivery and live expiry/download behavior |
| Rendering | Exercised FFmpeg assembly, native audio preservation, recorded WAV/MP3 mixing, immutable manifests and human review evidence | Real provider output formats, listening and continuity acceptance |
| Verification | Pinned local toolchain and offline real-media tests | Cross-platform execution and separately authorized live acceptance |

At planning time, the tools were absent from PATH. Implementation located the existing Rust 1.99.1 installation and FFmpeg/ffprobe, configured their paths for verification, and built current source. A local build does not establish live generation compatibility.

The film currently has approved Jenn face, flight wardrobe, and full-body references, plus Ralph's approved face. Ralph's new flight wardrobe and full-body images remain candidates. Aircraft exterior, cockpit interior, airfield, and cockpit location masters are missing. Both voice records remain unconfigured candidates. Planning work does not approve any of these.

## Decisions for this iteration

1. Keep production orchestration in Nimo and voice authoring external. OpenRouter remains the first gateway behind provider interfaces. Support another direct speech provider when required to use an externally selected voice safely; record the capability, cost, privacy, and credential decisions before implementation. Never assume a voice ID from one service works through another service or gateway.
2. Import voices from any supported provider or from real recordings. A director approves actual source assets and their character assignment, with rights/provenance. Nimo does not create a character voice from a description or generate voice-design auditions.
3. Use controlled dialogue from an approved provider voice ID or approved reference audio with a compatible backend. Keep existing experimental native audio separate from this milestone; it must not substitute a freshly prompted voice for the imported voice or become an automatic fallback. An approved identity sample is distinct from an approved recording of a scripted line.
4. Preserve all existing reference, voice, privacy, budget, screenplay, and director-approval gates. Do not fabricate a voice ID or recording to satisfy current validation. Extend the voice model and its approval rules deliberately.
5. Keep implementation evidence separate from live evidence. Documentation review, mock responses, and a successful submit are intermediate results. A live acceptance record must identify real downloaded, decoded media and actual or explicitly unresolved costs.
6. Make local media usable without a cloud storage account. Keep retention separate from provider delivery; implement a verified inline or native-upload route where supported, and retain S3 as an explicit option. Do not pass local paths to hosted APIs or publish a local asset server as an implicit workaround.

## P0 — Restore the local verification baseline

Scope: developer environment, `nimo doctor`, troubleshooting documentation, CI.

- Restore access to the pinned Rust toolchain and install or configure FFmpeg/ffprobe. Preserve the reviewed MSRV unless a separately justified toolchain change is necessary.
- Build the CLI from current source. Make `doctor` distinguish missing binaries, unusable codecs, inaccessible local media paths, unconfigured providers, unsupported input delivery, missing model caches, and unverified live integration. Missing S3 credentials are not a global readiness failure when another selected delivery route works. Normal doctor output must redact credentials and must not submit jobs or upload private references.
- Run the required checks and the generic fixture smoke. Require media integration tests to execute with FFmpeg rather than silently skipping them in the acceptance environment.
- Correct stale documentation that suggests `demo render` generates actor footage or works on an ordinary non-fixture scene. Keep test slates visibly labeled and restricted to fixture scenes.

Exit: source builds, offline tests and media smoke pass, and doctor reports the environment accurately. No live provider capability is claimed yet.

## P1 — Verify provider capabilities, costs, and media transport

Scope: `nimo-core` storage/delivery configuration, `nimo-provider`, model discovery, pricing, input delivery, production quotes.

- Compare current official API contracts with the Rust request/response types. Record the checked date, endpoint, capability fields, billing units, allowed controls, response formats, and documentation source in a provider compatibility note.
- Discover models at runtime. Do not promote documentation examples or a cheapest advertised price into a permanent production default or an endpoint cost ceiling.
- Establish conservative price bounds for each enabled operation: video/options, image/reference generation, controlled speech including reference-conditioned speech where supported, and any planning or paid review. Include all attempts and preparatory requests in the relevant consent and ledger. Unknown or unsupported units remain blockers. Externally paid voice-authoring costs are separate from Nimo's own production charges.
- Confirm identity-reference limits, frame controls, supported durations, resolution, output formats, and speech voice-ID/reference-audio capabilities. Reject controls that are unsupported or cannot be verified.
- Verify any provider-specific or account-specific voice ID through a documented capability path. Public stock-voice discovery is not evidence that a private custom voice exists or can be accessed through the gateway. Record unsupported imported voices as blockers without replacing them with another voice.
- Make local filesystem retention the default, with validated project-relative media paths and no required S3 credentials. Expose storage and input delivery as independent settings; preserve existing local media and deliberately configured S3 projects without moving artifacts.
- Honor a configurable media root and mounted-drive workflows using explicit validated roots, while retaining traversal/symlink protections and portable manifest references. Check writable locations and available disk space, stream large transfers, and preserve atomic output writes. An unavailable drive must produce an actionable error without removing media records or switching to cloud storage.
- Replace the current S3-or-unavailable delivery selection with typed, capability-aware input delivery. Implement a verified non-S3 path for local files using supported inline bytes/data URLs or native provider uploads and handles. Enforce the actual endpoint's size, MIME, reference-count, and upload-lifetime limits. Local execution backends may accept local paths; hosted APIs must receive an actual supported transfer representation.
- Keep S3-compatible delivery optional and explicit. Preserve hash checks, short-lived signed retrieval URLs, and documented object cleanup when S3 is selected. Do not enable cloud delivery merely because credentials are present. Do not expose a public bucket or local server/tunnel as an automatic substitute.
- Bind the chosen delivery mode and destination into the quote/consent, preserve all private-input rules for inline/native uploads, sanitize payloads and handles, and recover from expired uploads without duplicating an acknowledged video purchase. A delivery check that transfers private media must be explicit.
- Keep the current authenticated content-download path unless evidence requires a change. If a real endpoint needs a redirect, specify and test a constrained HTTPS destination policy, credential stripping, bounded downloads, and expiry handling before enabling it. Never enable unrestricted redirects or forward gateway credentials to an arbitrary host.
- Add offline contract tests for local storage with no S3 settings, supported inline/native-upload delivery, explicitly selected S3, unsupported local-to-provider transport, expired inputs, schema drift, unavailable capabilities, routing/privacy restrictions, billing ambiguity, failed downloads, unexpected media, and sanitized errors. These tests use dummy credentials only.

Exit: at least one proposed end-to-end configuration can deliver approved local references without a user-managed S3 bucket, with a documented request shape, conservative quote, and offline-tested transport behavior. S3 remains a separately selectable route. Real provider compatibility is still pending the live milestone.

## P2 — Import and approve externally prepared voices

Scope: `nimo-assets`, `nimo-core`, `nimo-cli`, `nimo-provider`, production preflight and quote hashing.

- Accept source audio exported from a voice provider or recorded from a person. Import a real provider voice ID when that is the selected synthesis source. Keep the source provider separate from the generation backend; selection of a provider is project data, not application canon.
- Copy imported audio safely into the character's voice library and validate real decoding, duration, sample rate, channels, size, and SHA-256. Preserve originals; use a separate derived file and provenance if normalization is needed. Header recognition alone is not adequate validation.
- Store source, language, rights/consent, optional transcript, provider/model constraints, real voice ID where applicable, reference/sample path and hash, version, and director approval. Keep credentials outside the project. An optional listening sample attached to a voice-ID assignment is archival evidence, not an instruction to clone it.
- Add CLI workflows to import, list pending voices, inspect/listen explicitly, assign a candidate to a character, and approve a specific version. All imports start as candidates. Preserve approved assignments and source audio; source, voice-ID, model/backend, or synthesis-input changes require a new approval and invalidate the applicable consent snapshot.
- Retain `nimo-voice/0.1` compatibility and existing history/unknown metadata without changing approval state. Document any additive fields. If distinguishing listening samples from synthesis references requires new schema semantics, version the schema and provide an explicit migration; do not retain the earlier plan's prompt-only schema expansion.
- Verify the selected synthesis route before paid work. An approved voice ID must be usable by the configured provider/account/model. Reference-conditioned generation from a real or synthetic recording must have documented input support, rights, privacy controls, output format, and bounded costs. The current live recording-reference path is explicitly blocked; implement and test a supported path before clearing that blocker.
- Generate exact canonical dialogue with the approved imported source and save the source hash or provider identity with each performance. Test that the actual request uses that source. Do not silently switch to a stock/default voice, infer a new voice from a text prompt, or treat a fixture sample as production identity.
- Keep identity samples separate from finished performances. A reference clip is not evidence that a scripted line has been spoken. An externally recorded exact dialogue line can be imported as a performance with explicit speaker, script text, timing, hash, and review, then assembled without speech synthesis.
- Voice descriptions, design prompts, audition generation for inventing voices, and creating/training provider voices are outside this iteration. Existing legacy style metadata should round-trip, but it is not a new voice-authoring feature or an approval substitute.

Exit: a generic project can import, inspect, and approve provider-created or real recorded voice assets; identify the compatible voice-ID, reference-audio, or recorded-performance route; and reject unsupported reuse. Source provenance, actual request identity, costs, approval invalidation, and compatibility are covered offline. Voice fidelity and lip sync still require review.

## P3 — Generate and review references inside Nimo

Scope: reference CLI/services, image provider types, shared production accounting, director tool permissions.

- Add typed image-generation inputs and a CLI generation workflow using entity descriptions, selected source images, a requested reference role, and explicit model/price capabilities.
- Register every generated result as a candidate with real bytes, SHA-256, MIME, dimensions, exact prompt, input asset IDs/hashes, provider/model, generation/job ID when supplied, usage/cost, and generation provenance. AI-created production candidates are distinct from synthetic test fixtures; fixture results never establish production canon.
- Add a pending-review list with readable entity/role/status/path information and explicit preview support. Keep approval a director action and reuse immutable reference versions. Agent tools may propose/generate within authorization but may not approve themselves.
- Generate shot first-frame candidates from approved character, wardrobe, vehicle, and location inputs when the chosen video model cannot accept enough simultaneous references. Preserve every source hash and require director approval before canonical video generation.
- Show whether the video request will use identity references or frame conditioning. Never silently combine mutually exclusive modes or claim that a composite guarantees identity fidelity.
- Budget image/keyframe generation, including ambiguous failures, through durable intents and reservations. Review pauses must not lose accumulated costs or authorize additional purchases.

Exit: a director can produce and approve a coherent reference set and shot frame using Nimo. The Hidden City still needs separate director decisions for Ralph's wardrobe, aircraft, cockpit, airfield, and any composite frames.

## P4 — Complete shot execution, timing, and review evidence

Scope: `nimo-production`, `nimo-media`, take/QC records and CLI status.

- Reuse durable submission intents, remote IDs, reservations, bounded retries, cancellation, and resume. Exercise interruption after acknowledgement and during downloads; recovery must not buy another take or discard earlier charges/history.
- Distinguish source shot duration, supported generation duration, and editorial in/out points. SC001 includes 5, 7, 9, 10, and 12-second shots; a model accepting only 4, 6, and 8 seconds cannot take those values unchanged.
- Prefer a discovered compatible model; otherwise propose a supported generation/edit plan. Keep the source script and shot IDs intact. A changed creative plan requires director approval. Splitting/extending a shot must be explicit, costed, and preserve dialogue exactly once; it is not an implicit fallback.
- Persist any trim window and validate that it cannot remove required dialogue. Stop with a timing blocker when speech cannot fit; do not speed it up, truncate it, or rewrite words silently.
- Verify downloaded bytes, hash, decode, dimensions, actual duration, and expected audio. Place synthesized or imported dialogue deterministically and report its synchronization limits. Preserve existing native-audio behavior for compatibility without using it as a fallback for unsupported imported voices.
- Record technical QC separately from human review of exact spoken words, speaker assignment, voice consistency, appearance, cockpit geography, and mouth movement. Requested script text is not a measured transcript. Automated transcription, if added, is advisory and any paid use is budgeted.
- Preserve provisional selections and explicit director take approval. Distinguish a playable review cut from a reviewed/approved result. Missing, invalid, or rejected dialogue cannot produce a falsely complete or approved report.
- Keep new review records versioned or backward compatible without mutating historical take, selection, or render artifacts. Document the schema and status transitions before implementing them.

Exit: offline end-to-end tests produce real decoded fixture MP4s using controlled speech and imported recorded performances, and prove the approval, recovery, timing, and spending invariants. Retain regression coverage for the existing experimental native-audio route. Fixture provenance remains visible in media and manifests.

## P5 — Complete one separately authorized live dialogue shot

Dependencies: P0 and the applicable video portions of P1, P3, and P4, approved relevant film references, a verified selected input delivery route, and provider access. The dialogue portion additionally requires P2, an approved imported voice assignment, and a compatible speech backend or recorded performance. S3 is optional.

- Start with a genuine silent visual test using `--skip-dialogue`, local reference files, and a verified non-S3 delivery route. Preserve voice approvals and the source screenplay; report the resulting dialogue scene as incomplete. This tests the video path without waiting for speech integration. A silent clip does not count as live speech verification.
- Use SC001-SH006 as the first dialogue acceptance shot: Ralph says exactly "Your mom is always right." Target its existing five-second editorial duration with a supported, explicitly planned generation duration.
- Use Ralph's approved external voice through the verified speech backend, or an approved exact recorded performance. Record whether the acceptance run exercises speech synthesis or only performance import; an imported finished line cannot count as live speech-provider verification.
- For each live test, review the model, input mode, selected delivery route, approved asset/profile versions, data transfer, attempt limit, and worst-case cost before obtaining an explicit capped purchase authorization. This plan itself grants no spending or infrastructure purchase permission.
- Run generation from Nimo, retain the remote job ID, poll to terminal state, download the real result, decode/probe it, and register a take. Do not turn a timeout or an ambiguous submission into an automatic repurchase.
- Listen and inspect the actual clip. Record exact-word fidelity, identity/wardrobe, voice suitability, mouth movement, and limitations. Reject or request another take within the remaining authorized scope when necessary.
- Record actual reported usage and conservative unresolved reservations. Store a sanitized canary report with the model/provider, capability/pricing evidence, input/output hashes, parameters, job IDs, transport outcome, review findings, and resume result.

Exit: a real local, playable reference-guided clip produced without a user-managed S3 bucket, followed by a Ralph dialogue clip with honest technical and listening-review evidence. Failed or unavailable integration stays documented as unverified/blocked; it is not replaced by mock output.

## P6 — Produce the complete scene and make it repeatable

- Import and approve Jenn's externally prepared voice assignment and complete the remaining reference requirements. Verify the scene-wide generation/edit plan against all ten shots and the four unchanged dialogue turns in canonical order and speaker attribution.
- Quote and obtain fresh explicit capped authorization for remaining work. Produce within the agreed attempt/parallelism limits, reuse completed work, and leave uncertain costs reserved.
- Assemble `compiled/review-vNNN.mp4` with matching timeline and provenance manifests. Target the existing 74-second editorial timeline; report duration deviations and require approval for source changes. Do not cut dialogue to hit the target.
- Verify that the final review uses downloaded production media, has usable audio for every required line, and has no missing-shot slates or test fixtures. Report incomplete coverage as partial. Report voice, face, geography, performance, and lip-sync findings separately from file validity.
- Exercise interrupted-run recovery and re-rendering without another purchase. Preserve previously approved takes and earlier renders.
- Update the CLI help, project-format docs, provider compatibility note, canary instructions, implementation status, and release notes from observed behavior. Add bounded director-agent access to the new proposal/generation workflows without approval privileges.

Exit: a real complete SC001 review MP4 and reproducible documented Nimo workflow. Only the director can mark its creative results approved. Further quality iteration remains separately scoped and budgeted.

## Verification and execution order

Implement P0 first, then provider contract/pricing work, voice import/approval and visual reference workflows, complete offline orchestration, the single-shot live acceptance, and finally the full scene. Build usable CLI increments. Voice preparation is intentionally external and may use any provider interface or a real recording; Nimo's import and production workflow runs through its CLI.

Each code milestone must pass:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Run offline when dependencies are cached, use the locked dependency set, and set `NIMO_REQUIRE_FFMPEG=1` for the media acceptance run. Use generic original fixture projects and dummy credentials. Automated tests must not load real provider credentials or submit chargeable requests. Include CLI-level coverage for missing setup, local storage without S3 credentials, explicit delivery selection, imported synthetic/real voice sources, candidate rejection, approval changes, exact dialogue assignment, transmitted voice identity/reference, unsupported provider reuse, duration mismatch, privacy rejection, quote changes, media corruption, and resume without resubmission.

The local film project can be validated read-only separately. Its approvals and assets are production data, not test fixtures. Run paid checks only through the explicit manual canary workflow. Record source verification and live verification independently in implementation status.

## Provider documentation reviewed for planning

OpenRouter documents asynchronous video jobs, model capability discovery, separate frame/reference input modes, and optional generated audio. These are API contract inputs to P1, not evidence of a successful Nimo integration. See the [official video guide](https://openrouter.ai/docs/guides/overview/multimodal/video-generation) and [video model API](https://openrouter.ai/docs/api/api-reference/video-generation/list-all-video-generation-models).

Speech voice identifiers, reference-audio acceptance, output formats, and routing behavior are model/provider dependent. Verify the selected combination against the [official speech guide](https://openrouter.ai/docs/guides/overview/multimodal/tts) and the selected source/backend provider's official documentation before enabling it. No model ID, price, or voice name in an example is a permanent compatibility promise.

## Immediate next work

Refresh a compatible model and its endpoint evidence, review the silent shot's quote and input mode, and obtain an explicit capped authorization before the non-S3 live canary. Inline transport and the implemented pricing/reference contracts are documented and mock-tested; actual consumption, charges, and downloaded media remain unverified. Speech-provider acceptance remains separate from recorded-performance assembly. Cross-platform behavior and all film-specific quality judgments still need their own acceptance evidence.
