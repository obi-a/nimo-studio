# Project format: nimo-project/0.1

`nimo.toml` marks a film project. The software repository and film repositories are independent. Projects work without Git; cloning metadata does not transfer ignored movie bytes.

The initial format and command contracts are specified in `NIMO_STUDIO_V0.1_IMPLEMENTATION_PLAN.md`. Newer or unknown schema identifiers are rejected. `studio.toml` is legacy migration input, never an interchangeable marker.

Scenes use uppercase IDs `SC001`, `SC002`, etc. Shots use `SC001-SH001`. Entity IDs are lowercase ASCII slugs. Scene directory slugs may change while IDs stay stable. Entities have `id` and `title` frontmatter in `character.md`, `vehicle.md`, or `location.md`.

Markdown frontmatter is typed YAML. Bodies are preserved byte-for-byte unless the director authorizes a prose edit. Unknown noncritical metadata survives round trips. Paths in manifests are project-relative; traversal, escaping symlinks, duplicate IDs, and case collisions are errors.

Shot metadata supports `characters`, `vehicles`, `location`, `wardrobe`, `reference_requirements`, and `dialogue`. Explicit role requirements may pin `asset_id`. Reference resolution uses pinned versions, shot/scene wardrobe choices, and approved defaults. A missing shot location inherits the scene location. Dialogue shots require an approved wardrobe as well as identity, set, and voice dependencies.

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

Take, run, QC, selection-event, and render JSON records carry independent `nimo-…/0.1` schemas. Takes live in `production/takes`, immutable selection events in `production/selections`, and sanitized run ledgers in `production/runs` within each scene. Video/audio bytes are ignored by default; references carry SHA-256 hashes and relative paths. Agent cost summaries live in the project's root `production/agent-sessions`; conversations and proposals stay local under `.nimo/state/agent-sessions`.

Review renders are immutable `compiled/review-vNNN.mp4` files with matching `.manifest.json` and `.timeline.json` records. Selected media must exist, match hashes, and decode. Partial renders contain visible missing-shot slates. `fixture: true` identifies synthetic or mocked material; no such output is claimed as live AI film.

Templates are embedded in the executable and versioned as `nimo-template/0.1`. The original demo, The Lantern Survey, is unrelated to proprietary film projects.
