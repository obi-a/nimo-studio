# Providers and private inputs

OpenRouter is accessed through typed provider-neutral Rust interfaces. Automated tests use loopback HTTP servers with `test-key` or an in-process fixture provider; no live credentials are read by tests.

The verified API contract is recorded against the official video-generation, image-generation, and TTS documentation. Older `create-videos` and `list-videos-models` documentation URLs in the original specification have moved to `submit-a-video-generation-request` and `list-all-video-generation-models`.

- Video uses POST `/videos`, GET `/videos/{id}`, and GET `/videos/{id}/content?index=0`. Acceptance is not completion. An ambiguous POST is never retried automatically.
- Image outputs are decoded base64 raster bytes and validated before use. Generated references remain candidates.
- Speech returns audio bytes, not JSON. MP3 is requested for stored dialogue. Unspecified PCM sample rates are never guessed.
- Model catalogs are cached locally. Paid production refreshes discovery. Unknown capability limits and ambiguous price units block paid requests. In particular, a SKU named `generate` does not establish per-second billing; the application refuses to infer its unit.
- Live voice cloning and paid vision QC require additional verified capability/cost bounds; unsupported controls must fail explicitly. Lip sync is always reported as unverified.
- Real credentials go to the official HTTPS OpenRouter origin by default. An operator may explicitly trust a proxy with comma-separated exact HTTPS origins in `NIMO_TRUSTED_OPENROUTER_ORIGINS`; `OPENROUTER_BASE_URL` must still use `/api/v1/`. This trust decision permits sending credentials and private inputs to that origin. Explicit mock mode requires `NIMO_ALLOW_MOCK_PROVIDER=1`, a loopback base URL, and `OPENROUTER_API_KEY=test-key`.
- Downloads use the authenticated content endpoint and reject redirects, avoiding arbitrary signed-host fetches. If an endpoint requires an external redirect, production stops rather than relaxing the host boundary.
- Text inference obtains conservative maximum prompt/completion/request prices across discovered endpoints. A model catalog's advertised minimum is not sufficient authorization. Separate unbounded reasoning billing blocks paid use. Live speech endpoint bounds are not yet verified and therefore controlled speech production fails closed; mock speech validates the request/download/mix contracts.
- Approved first/last frames use the model's declared frame controls. Other resolved references remain in the take's provenance, and the frame-guidance compromise is disclosed. Nimo does not combine unsupported identity and frame inputs silently.
- Text routing forwards privacy/provider exclusions. The video adapter blocks ZDR requirements, nonempty provider exclusions, and a data-collection-deny policy because it cannot verify those controls for video.

For private video references, configure a private S3-compatible bucket using `NIMO_S3_BUCKET`, `NIMO_S3_REGION`, and optionally `NIMO_S3_ENDPOINT`. Supply credentials only through `NIMO_S3_ACCESS_KEY_ID`, `NIMO_S3_SECRET_ACCESS_KEY`, and optional `NIMO_S3_SESSION_TOKEN`. Project/user settings may contain the nonsecret endpoint, region, and bucket.

The application uploads approved, hash-verified references and supplies one-hour presigned retrieval URLs. URLs are never stored in Git-tracked manifests. Use a bucket lifecycle expiration rule to remove staging objects; do not make the bucket public. A URL's expiry does not delete the underlying object. The application does not provision cloud infrastructure.

Live OpenRouter and S3 behavior remains unverified until an explicitly authorized canary is recorded. Asynchronous video is not ZDR eligible. A local budget cannot reverse external charges already accepted by a provider.
