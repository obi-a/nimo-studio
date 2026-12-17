# Media storage and provider input delivery

Status: accepted; local media roots and inline image/video delivery implemented and mock-tested against documented contracts. Manual non-S3 video attempts have downloaded and decoded production media with provider-reported costs reconciled; creative and complete-scene acceptance remain pending.

## Decision

The local filesystem is the default and a first-class media storage option. S3-compatible storage is optional. Importing, approving, inspecting, validating, or rendering local assets must not require a cloud storage account. The live production plan must include a verified route from local reference files to a supported generation provider without a user-managed S3 bucket.

Local media is a core filmmaking workflow. Projects and media must be usable on local or mounted drives for offline browsing, validation, and rendering. Retain references, voice samples, takes, audio, and finished renders locally; do not upload or synchronize the full library automatically. Transfer only the approved inputs required for an explicitly selected remote operation.

Media storage and provider input delivery are separate concerns:

- Storage determines where reference images, voice samples, takes, audio, and renders are retained. Project manifests use portable relative paths and content hashes. Local originals and approved artifacts remain available regardless of temporary remote delivery.
- Delivery determines how the selected backend receives an approved input. A hosted provider may support inline bytes/data URLs, a native file upload and returned handle, or an HTTPS retrieval URL. A local execution backend may accept a filesystem path. Each transport must be documented and verified for the actual endpoint/model before use.

Local storage does not imply that a remote provider can access a local pathname. Do not send `file://` or localhost URLs to hosted generators, expose a project directory, or start a public server/tunnel to make local mode appear to work. If a selected backend has no verified non-S3 delivery route, report that incompatibility and allow selection of another supported backend or explicit S3 delivery.

## Implementation requirements

1. Keep media retention and delivery configuration independent. A local media project may explicitly choose S3 for temporary delivery without moving its authoritative asset library. Cloud credentials remain optional and outside project files.
2. Generalize the existing URL-returning `AssetStager` interface into typed, capability-aware delivery results. Support the actual documented input representations rather than disguising all transport types as URLs.
3. Prefer a verified direct delivery route for local files in the default configuration. Do not select S3 merely because credentials happen to exist; use it only when explicitly configured. Preserve compatibility for projects that intentionally configured S3, with the selected delivery mode visible in preflight.
4. Read approved local bytes safely, enforce path/size/MIME limits, and verify hashes before delivery. Inline data and native uploads remain transfers of private inputs and must satisfy the same provider, rights, privacy, and spending rules as URL delivery.
5. Bind the delivery choice, provider destination, capabilities, source hashes, upload costs, and applicable privacy disclosure into the production plan. Keep inline payloads, signed URLs, and bearer-like file handles out of logs and versioned manifests. Retain only safe recovery identifiers when the provider contract permits them.
6. Reuse uploads/handles only within their documented scope and validity. Resume must renew delivery from the same approved bytes when necessary without resubmitting an acknowledged video purchase. Explicit S3 delivery retains short-lived signed URLs and a documented cleanup policy.
7. Offline tests must cover local storage with no S3 configuration, provider-supported inline/upload delivery, explicitly selected S3, unsupported transport, payload limits, hash changes, privacy rejection, and expiry/recovery. All test media carries fixture provenance.
8. Live acceptance must include one genuine reference-guided clip using local files and a verified non-S3 delivery route. Documentation or a mocked upload is not proof that the provider consumed those files.
9. Treat large media and mounted drives as normal workloads. Honor the configured media root, check writable paths and available space before downloads/renders, stream large files within bounded memory, and preserve atomic writes and immutable versions. Report an unavailable drive without deleting records, fabricating replacement media, or changing storage backends automatically. Keep path traversal and symlink protections; any externally located media root must be explicitly configured and validated.

## Current implementation boundary

The executable defaults to local retention and local inline image delivery. `media/...` manifest paths resolve through `storage.media_root`; legacy project-relative paths retain their existing location. Explicit existing absolute roots support mounted drives; unavailable drives fail without being recreated or replaced. Reference and voice libraries remain project-relative. Original artifacts are not migrated automatically.

`delivery.mode` selects `local`, `s3`, or `none`. A legacy explicitly configured staging bucket continues to select S3 when no mode is set; credential presence alone does not. Typed delivery values keep inline payloads out of persisted records. Inline delivery supports the image API and declared OpenRouter video data-URL contracts, with a conservative 4 MiB per-image limit and 16 MiB video JSON limit. Read-only preflight validates the selected inputs before spending. Reference counts still require explicit metadata or an exact reviewed provider/model revision, whose sources and restrictions are bound into consent; see [video compatibility](../providers.md#video-catalog-compatibility--checked-2026-11-24). Documentation and HTTP mocks establish the implementation contract. Separately authorized manual attempts accepted inline references, downloaded and decoded real output, and reconciled reported costs; visual fidelity, human acceptance and unresolved submissions remain separate findings in [implementation status](../IMPLEMENTATION_STATUS.md).
