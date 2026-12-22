# Local production workflow

These commands operate on a separate film project. Pass `--project /path/to/film` before each command or run from inside that project. Use [headless casting and performance review](voices.md) to generate original voices in Nimo. The import workflow below also accepts externally prepared voices and recordings.

## Retain media locally

Local storage needs no cloud account. New generated video, dialogue and imported performances use logical `media/...` paths. Set a media root before generating assets:

```sh
nimo config set storage.media_root media --scope project
# Or an existing mounted directory (use user scope for a machine-specific path):
nimo config set storage.media_root /Volumes/FilmDrive/my-film --scope user
nimo config set delivery.mode local --scope project
nimo doctor
```

References and character voice libraries stay inside the project. Existing `scenes/...` takes and renders retain their locations. Changing the media root does not move files: copy the existing media tree deliberately before changing it. Absolute roots must already exist. An unavailable root blocks access rather than creating a substitute directory. Renders remain in the scene's versioned `compiled/` directory; put the project itself on a mounted drive to retain those there too.

`delivery.mode` controls remote input transfer independently. Local inline delivery supports image generation and compatible OpenRouter video inputs, with at most 4 MiB per image and 16 MiB of video JSON. S3 remains explicitly selectable. Nimo sends only the selected approved inputs and never uploads the full library. Offline inspection and rendering need neither delivery nor provider credentials. Refresh video discovery and the chosen model's endpoint bounds before quoting:

```sh
nimo models list --kind video --refresh
nimo models show CHOSEN_MODEL --kind video --refresh
nimo shot generate SHOT_ID --dry-run --skip-dialogue --video-model CHOSEN_MODEL --max-attempts 1 --budget-usd CAP
```

Inspect `reference_limit`, `raw.nimo_video_reference_contract`, endpoint evidence, and the resulting quote. Unknown reference capacity stays blocked; approve a composite first frame or choose a documented compatible model deliberately. Refreshing metadata is not spending consent. See [current compatibility limits](providers.md#video-catalog-compatibility--checked-2026-11-24).

## Import an externally prepared voice

For an explicitly chosen exploratory review, custom voices can be deferred:

```sh
nimo scene produce SCENE_ID --experimental-native-audio --video-model CHOSEN_MODEL --max-attempts 1 --dry-run --budget-usd CAP
```

This run mode asks the video provider for voices and ambience and retains that native audio during review assembly. Only each shot's assigned dialogue is requested, with ambience and no words on dialogue-free shots. It requires declared model audio support, exact source timing, approved visual references, canonical dialogue coverage and the normal explicit spending consent. Custom voice files are neither read for synthesis nor approved or reassigned by this mode. Default production continues to require approved custom voices or performances. Native voice identity and exact spoken words can vary and require listening review; this does not satisfy controlled-voice acceptance. Native mode cannot be combined with `--skip-dialogue`.

The workflows below remain the route for stable custom voices and exact recorded performances.

```sh
nimo voice import CHARACTER_ID /path/voice.wav --provider recorded --rights consented
# Or a provider voice ID, optionally with an archival listening sample:
nimo voice import CHARACTER_ID /path/sample.mp3 --provider SOURCE_PROVIDER --voice REAL_VOICE_ID --model BACKEND_MODEL --rights licensed
nimo voice pending
nimo voice inspect CHARACTER_ID-voice-v001
nimo voice approve CHARACTER_ID-voice-v001 --confirm
```

Imports decode WAV/MP3 audio fully, copy bounded source bytes, record hashes/format metadata, and create versioned candidates without changing the active assignment. Approval creates an immutable record and selects that version; previous active bytes are retained in history. Inspect returns a verified local path for explicit playback in your player. A voice-ID listening sample is archival and is never implicitly supplied for cloning. A recording-only import is a synthesis reference, requiring a separately verified compatible backend. Approval establishes the assignment and rights; it does not establish provider compatibility. An omitted backend remains `not-configured` and blocks synthesis.

## Import a finished scripted line

```sh
nimo performance import SHOT_ID /path/exact-line.wav --turn 1 --rights consented
nimo performance list SHOT_ID --pending
nimo performance inspect PERFORMANCE_ID
nimo performance approve PERFORMANCE_ID --confirm
```

Turns are one-based in the shot's canonical dialogue list. Import binds the file to that exact speaker/text, shot timing and approved character voice assignment. Listen before approving: `--confirm` records the director's review of the words, identity and performance; Nimo does not claim to have transcribed the recording. The most recently approved performance for each turn takes precedence over synthesis. A changed script, assignment or recording blocks reuse. New approvals preserve earlier records. Approved complete performances need no speech backend, synthesis request or speech catalog. Overlong dialogue is rejected, never sped up or cut to fit. Lip sync remains unverified.

The additive `nimo-performance/0.1` records live in the scene's `production/performances/{candidates,approved}/`; audio uses content-addressed local media paths. `nimo-voice/0.1` retains its existing semantics. New voice metadata includes `asset_id`, `version`, `source_provider`, `synthesis_backend`, decoded `audio` metadata and optional archival `sample` or `reference_transcript`. Existing unknown voice metadata is preserved in assignment history.

## Generate visual candidates

```sh
nimo models list --kind image --refresh
nimo models show CHOSEN_IMAGE_MODEL --kind image --refresh
nimo refs generate --entity ENTITY_ID --role wardrobe-flight --source APPROVED_ASSET_ID --model CHOSEN_IMAGE_MODEL --prompt 'Flight wardrobe reference' --budget-usd CAP --dry-run
nimo refs generate --entity ENTITY_ID --role wardrobe-flight --source APPROVED_ASSET_ID --model CHOSEN_IMAGE_MODEL --prompt 'Flight wardrobe reference' --budget-usd CAP
nimo refs pending
nimo refs inspect CANDIDATE_ID
nimo refs approve CANDIDATE_ID --confirm
nimo refs runs
```

For a shot-specific composite, add `--shot SHOT_ID --role first-frame` (or `last-frame`). Nimo includes the shot/scene direction and resolves the shot's approved visual masters without requiring voice configuration. Missing or unapproved masters block the request. The generated frame remains a candidate belonging to the chosen entity; approve it separately, then pin its ID in the shot's `reference_requirements`. This makes frame conditioning explicit and preserves all contributing source hashes. It does not guarantee identity fidelity.

Refreshing a model fetches endpoint capabilities and conservative image-unit billing bounds for offline quoting. Token/megapixel/unknown units block generation. Each real generation needs explicit capped spending consent; noninteractive callers also need `--approve-spend`. Quotes bind routing/privacy, destination, prompt, inputs, model/pricing and delivery. Generation records retain costs and input provenance, never inline bytes or signed URLs. Results always start as candidates; spending consent does not approve canon. Unknown costs stay reserved.

If registration was interrupted after bytes arrived, `nimo refs recover REFERENCE_RUN_ID` verifies and registers those bytes without another request. It is idempotent. An uncertain request with no verified local result requires manual provider reconciliation; recovery never buys a replacement. `nimo costs` includes reference runs as well as scene production.

## Plan generation duration explicitly

For a five-second shot when the chosen model supports six seconds, use `--generation-duration 6` on `shot generate` or `scene produce`. The quote includes the six-second purchase and five-second editorial duration; rendering trims the tail and preserves the original take. Shorter generation, unsupported durations, dialogue overflow and native-speech trimming are blocked. A silent `--skip-dialogue` test does not require configured voices and leaves the dialogue scene incomplete. Real video delivery and pricing must still pass preflight. See the [canary procedure](live-canary.md) for remaining live acceptance.

## Record human review separately

```sh
nimo take review SHOT_ID TAKE_ID --words pass --speaker pass --voice pass --appearance pass --geography pass --mouth-movement uncertain --notes 'Reviewed dialogue and continuity; mouth movement needs work' --confirm
nimo take reviews SHOT_ID TAKE_ID
nimo take select SHOT_ID TAKE_ID --confirm
```

All findings default to `uncertain`. Review appends immutable evidence bound to the take, script and voice files; it does not select or approve a take. A changed snapshot makes the findings stale. Render manifests expose `human_reviews` and selection status separately. Failed dialogue findings block a complete render; an explicitly partial render remains possible. A playable file, a technically complete cut, and a director-approved selection remain distinct. Lip sync is reported as unverified.
