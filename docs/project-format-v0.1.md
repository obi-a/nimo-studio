# Project format: nimo-project/0.1

Native editorial plans use the additive [`nimo-edit/0.1` and `nimo-film/0.1` formats](editorial.md). They preserve source takes and publish separate provisional review versions. Existing project, selection and render formats retain their meanings.

`nimo.toml` marks a film project. The software repository and film repositories are independent. Projects work without Git; cloning metadata does not transfer ignored movie bytes.

The initial format and command contracts are specified in `NIMO_STUDIO_V0.1_IMPLEMENTATION_PLAN.md`. Newer or unknown schema identifiers are rejected. `studio.toml` is legacy migration input, never an interchangeable marker.

Scenes use uppercase IDs `SC001`, `SC002`, etc. Shots use `SC001-SH001`. Entity IDs are lowercase ASCII slugs. Scene directory slugs may change while IDs stay stable. Entities have `id` and `title` frontmatter in `character.md`, `vehicle.md`, or `location.md`.

Markdown frontmatter is typed YAML. Bodies are preserved byte-for-byte unless the director authorizes a prose edit. Unknown noncritical metadata survives round trips. Paths in manifests are project-relative; traversal, escaping symlinks, duplicate IDs, and case collisions are errors.

New media manifests use a logical `media/...` namespace resolved through `storage.media_root` (default `media`). This may be a safe relative directory or an explicitly configured existing absolute root on a mounted drive. Legacy paths, references and voice libraries remain project-relative. No files are moved automatically when configuration changes. Storage and `delivery.mode` are independent; see [local production](local-production.md).

Shot metadata supports `characters`, `vehicles`, `location`, `wardrobe`, `reference_requirements`, and `dialogue`. Explicit role requirements may pin `asset_id`. Reference resolution uses pinned versions, shot/scene wardrobe choices, and approved defaults. A missing shot location inherits the scene location. Dialogue shots require an approved wardrobe as well as identity, set, and voice dependencies.

The explicitly selected native-audio review mode uses provider-generated voices instead of custom voice dependencies; it does not change any voice assignment's approval state. Visual dependencies and canonical dialogue validation remain mandatory. `PlannedShot.transmitted_references` and take provenance retain the IDs actually sent. All resolved role records remain in `references`, including aliases for the same image. Reference mode transmits identical SHA-256/MIME image bytes once; first and last frame controls remain distinct even when they use identical bytes. Quotes count the actual transmitted image inputs.

```yaml
dialogue:
  - speaker: ada
    text: "The light is moving."
    offset_seconds: 0.25
reference_requirements:
  - entity: harbor
    role: first-frame
    asset_id: harbor-first-frame-v001
```

Dialogue offsets are seconds within a shot. Unspecified turns are placed sequentially using probed audio duration. Overflow blocks assembly rather than silently speeding up or cutting words.

Declare source dialogue in scene frontmatter using the same canonical `speaker`/`text` format, or use one `SPEAKER: exact text` line per turn under `## Dialogue` (bold speaker labels are accepted). A noncanonical label requires a scene `speaker_map`, for example `speaker_map: {CAPTAIN: ada}`. Ambiguous labels block generation. Full plans must preserve every turn's exact words, canonical speaker, and order; omission, repetition, reassignment, and reordering require a director-approved source edit. Partial shot proposals must preserve an ordered subset. Shot dialogue is required whenever `requires_dialogue` is true, and declaring dialogue turns activates all dialogue gates even if that flag is false.

Reference manifests use `nimo-references/0.1`; voices use `nimo-voice/0.1`; selected takes use `nimo-selections/0.1`. Imported references are always candidates. Approval creates immutable copies and approval records. Rights are `unknown`, `original-fiction`, `licensed`, or `consented`; unknown rights block approval and paid canon production. Fixture assets and voices never satisfy live canon requirements.

Imported voice candidates live in `characters/ID/voices/candidates`; immutable approvals live in `voices/approved`, active assignment in `voice.yaml`, and previous assignment bytes in `voices/history`. Additive metadata distinguishes archival samples from synthesis references. Exact scripted recordings use separate `nimo-performance/0.1` candidate/approval records with script, assignment and audio hashes. See [workflow and metadata](local-production.md). Root `production/reference-runs` stores `nimo-reference-run/0.1` image-generation intents, sanitized provenance and ledgers; image output remains a candidate until separately approved.

Take, run, QC, selection-event, and render JSON records carry independent `nimo-…/0.1` schemas. Takes live in `production/takes`, immutable selection events in `production/selections`, and sanitized run ledgers in `production/runs` within each scene. Video/audio bytes are ignored by default; references carry SHA-256 hashes and relative paths. Agent cost summaries live in the project's root `production/agent-sessions`; conversations and proposals stay local under `.nimo/state/agent-sessions`.

Run jobs have an optional additive `error_context` object for provider diagnostics; absent fields deserialize as null. Transport flags, elapsed milliseconds, HTTP status, retry hints and a validated reported generation header can aid investigation without storing private response bodies. A reported ID in this object does not populate `remote_id` or establish acceptance, completion, no charge, or permission for another attempt. Uncertain server errors leave both the job and run in `submission_uncertain` and retain the original reservation.

Review renders are immutable `compiled/review-vNNN.mp4` files with matching `.manifest.json` and `.timeline.json` records. Selected media must exist, match hashes, and decode. Partial renders contain visible missing-shot slates. `fixture: true` identifies synthetic or mocked material; no such output is claimed as live AI film.

Human take reviews use immutable `nimo-take-review/0.1` records in each scene's `production/take-reviews`. A director records `pass`, `fail`, `uncertain`, or `not_applicable` for `words`, `speaker`, `voice`, `appearance`, `geography`, and `mouth_movement`, with optional notes. The review snapshot binds the take, shot/script and active voice-file hashes. New findings append a record; they do not mutate the take or select/approve it. A changed snapshot makes earlier findings stale. Render manifests expose `human_reviews` independently of technical completeness and take selection. Current failed dialogue findings block a complete render; `--allow-partial` retains an explicitly partial review. Unknown lip sync remains unverified even when a director records mouth-movement observations.

Templates are embedded in the executable and versioned as `nimo-template/0.1`. The original demo, The Lantern Survey, is unrelated to proprietary film projects.

## Spatial continuity

Add an optional `spatial.yaml` next to a recurring set's `location.md`. Every shot at that location inherits its default view. Set `spatial_view: close` in shot frontmatter to switch views. A shot's explicit location takes precedence over the scene location. The example below assumes a character named Ada and an approved office master. Substitute your own registered IDs.

```yaml
schema: nimo-spatial/0.1
location_id: office
anchors:
  desk: Front-left corner of the fixed desk
  window: Lower-right corner of the window frame
placements: {ada: desk}
constraints:
  - Keep the desk parallel to the window. The chair stays fixed when someone turns.
default_view: wide
views:
  wide:
    direction: Locked view from the doorway
    references:
      - {entity: office, role: location-master, asset_id: office-location-master-v001}
    points: {desk: [0.25, 0.70], window: [0.72, 0.45]}
    tolerance: 0.05
  close:
    direction: Frame the desk occupant from the window side
```

Use slug IDs. Define 1–64 fixed anchors and optional character placements. Nimo includes placements only for characters listed in the shot. Keep shared constraints cast-neutral. View references pin exact versions for the location or a vehicle in the shot. Conflicting explicit pins block validation. Existing reference approvals, rights, hash checks, provider limits and frame-mode delivery rules apply. The effective layout enters the video quote, prompts, take provenance and director review snapshot.

Run `nimo scene spatial SC001 --json` to inspect resolved layouts and visual blockers. Add `--check` to inspect selected source takes locally with FFmpeg. Use `--shot SC001-SH002` to narrow the report. These commands leave selections and approvals untouched. New generations record spatial evidence alongside structural QC. Spatial findings never trigger an automatic purchase.

For a fixed camera, mark 2–8 distinctive, unobstructed landmarks on the **first** pinned image. Each pair is horizontal and vertical position in fractions of the image, measured from the top left. Choose points away from edges. The checker searches nine samples for matching image patches. It compares position and pairwise displacement vectors in normalized image coordinates. The tolerance defaults to 0.05 and must be positive and at most 0.25. Leave points out for moving cameras or views without a matching reference.

`drift` flags a deviation beyond tolerance. `uncertain` indicates insufficient evidence, including obscured or ambiguous landmarks. `within_tolerance` covers only the sampled matches. Views without points require `manual_review`. A human still needs to assess physical scale, camera perspective and movement between samples. Check `layout_matches_production` when comparing older takes to updated layouts.
