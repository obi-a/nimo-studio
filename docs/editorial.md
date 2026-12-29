# Native editorial workflow

Nimo's `media`, `edit` and `film` commands support local, non-destructive editing. Agents can inspect generated footage, move picture cuts independently of dialogue, reframe, match basic color, mix approved sound, add timed text and assemble scene edits. These commands make no provider requests. All results are provisional review artifacts.

## Inspect and draft

Run from a film project or supply `--project PATH`. Use real take IDs from `nimo take list SHOT_ID --json`.

```sh
nimo doctor --json
nimo media inspect TAKE_ID --json
nimo media contact-sheet TAKE_ID --start 0 --end 2 --fps 4 --json
nimo media frames TAKE_ID --start 0.5 --end 1.5 --fps 24 --json
nimo media audio TAKE_ID --start 0 --end 2 --json
nimo media waveform TAKE_ID --start 0.5 --end 1.5 --json
nimo edit init SC001 --json
```

Doctor advertises `editorial.schemas`, `commands`, `operations` and the 48 kHz sample rate. FFmpeg/ffprobe availability and encoders are reported separately. Required filters and fonts must be available in the selected FFmpeg build. The commands respect `NIMO_FFMPEG`, `NIMO_FFPROBE` and configured local/mounted media roots.

Timed titles require FFmpeg's [`drawtext` filter](https://ffmpeg.org/ffmpeg-filters.html#drawtext) with font fallback. On macOS, run `brew install ffmpeg-full` and put the [full build](https://formulae.brew.sh/formula/ffmpeg-full) first on `PATH`. In fish, run `fish_add_path (brew --prefix ffmpeg-full)/bin`.

Inspection accepts registered take IDs or explicit project-relative media paths. Registered bytes must match their hashes. Rendered sources with manifests are hash-checked. An explicit unregistered file remains marked unapproved. Extraction creates a unique `.nimo/editorial-inspection/` directory with paths, provenance and the requested source window. Each window is at most 60 seconds and 600 frame samples. Contact sheets contain at most 100 frames. Images, waveforms and extracted audio need the host's actual perception tools to support creative claims.

`edit init` starts from the existing selected takes and retains complete registered audio. It needs complete local coverage and a valid dialogue assignment. It writes a new draft and returns its actual path. It never replaces approved selections. Modify that draft or save another JSON draft through ordinary file tools.

```sh
nimo edit show scenes/SC001-example/editorial/edit-v001.json --json
nimo edit validate scenes/SC001-example/editorial/edit-v001.json --json
nimo edit render scenes/SC001-example/editorial/edit-v001.json --json
nimo edit versions SC001 --json
nimo edit compare SC001 --from 1 --to 2 --json
```

Replace the example plan path with the path returned by `init`. Validation reads source records and probes media without writing files. Comparison returns the two frozen plans. Inspect the corresponding movies to judge perceptual differences.

## Edit format

The public `nimo-editor` Rust types define the strict JSON `nimo-edit/0.1` contract. Unknown fields are rejected. A plan contains `scene_id`, `source_snapshot_sha256`, `output`, `picture`, optional `audio`, optional `titles` and `notes`. The source snapshot binds scene/shot documents, referenced voice assignment files and resolved spatial layouts. A source change requires a fresh plan.

`output` specifies even pixel dimensions from 16 through 8192 and rational `fps` with positive `numerator` and `denominator`. Supported output frame rates range from 1 to 120 fps. Rational rates such as 30000/1001 do not depend on rounded decimal frame counts.

Each picture entry has a registered `take_id` and `sha256`, source timestamps `source_in` and `source_out`, output `at_frame` and `frames`, and an editorial `reason`. Source timestamps use integer `ticks` and rational `time_base`. For example, `{"ticks":30,"time_base":{"numerator":1,"denominator":30}}` identifies one second in a 30 fps source. Out points are exclusive. Source timestamps preserve elapsed presentation time for mixed/variable frame rates. Output placement always uses output frames.

Optional picture settings include `speed` as a rational ratio, `hold_frames`, a `transform`, and an incoming `transition`. Frame count must agree with the source interval divided by speed plus any hold, allowing one output frame of boundary rounding. Native-speech drafts round their last picture frame upward to retain the full soundtrack. Speech shot footage cannot be deliberately sped up or held through this interface.

A transform may contain a pixel `crop` with `x`, `y`, `width`, `height`, centered `zoom_start` and `zoom_end`, exposure, contrast, saturation and warm/cool temperature. Zoom ranges from 1 to 4. Exposure and temperature range from -1 to 1. Contrast and saturation range from 0.1 to 4. Defaults preserve the image. A dissolve overlaps the preceding clip by its incoming transition frame count. A fade starts from black without overlap. A cut has no transition frames. The timeline must be continuous.

Audio entries identify their `source` and registered `sha256`. Source kinds are `take` with `take_id`, `dialogue` with `take_id` and zero-based `track`, and approved `asset` with `asset_id`. All sample positions refer to decoded 48 kHz audio. Use `source_in_sample`, exclusive `source_out_sample`, `at_sample`, gain in dB, optional fade sample counts and `duck_for_dialogue`. Picture cuts and audio placement are independent. Multiple background tracks can be mixed, faded and explicitly ducked against dialogue.

Canonical dialogue must remain complete, in order and exactly once. Protected performances retain their whole sample interval at original speed, without fades or ducking. Native speech retains its existing uncertainty and cannot be trimmed without verified boundaries. Explicitly disabled provider audio cannot be reintroduced through the take-audio source. Current rejected human dialogue findings block editorial use. The editor never converts its own creative judgment into human review evidence.

Timed text entries contain `text`, `at_frame`, `frames`, optional `size`, and `position` (`top`, `center`, `bottom`). They support basic titles, subtitles and credits. Text is passed through staged files with literal expansion disabled. Advanced typography, rotoscoping, generative repair and verified lip-sync correction are outside this interface.

## Sound assets and rights

```sh
nimo media import /path/to/room.wav --kind ambience --rights consented --json
```

Imports support WAV/MP3, fully decode recordings and preserve hashes. Kind is `ambience`, `effect` or `music`. Rights are `unknown`, `original-fiction`, `licensed` or `consented`. All imports begin as candidates. The director may explicitly approve a rights-cleared candidate with `nimo media approve ASSET_ID --confirm`. Approval creates an immutable record. The agent cannot approve a sound asset on the director's behalf. Tests use `--fixture` for synthetic provenance. Nimo mixes supplied audio and does not generate music.

## Publication and film assembly

Each render stages its movie, exact plan, timeline and manifest together, verifies the output, and publishes a new scene `compiled/edit-vNNN/` directory. `review.mp4`, `plan.json`, `timeline.json` and `manifest.json` form one immutable version. The manifest records hashes, output parameters, fixture status, warnings and source human-review records. A review cut does not approve its underlying takes or establish exact native wording or lip sync.

Film plans use `nimo-film/0.1` with an ordered `scenes` list. Each entry names `scene_id`, editorial `version` and the rendered movie's `sha256`. Optional `transition_frames` selects a uniform overlap between scenes. All scene edits must use matching dimensions and rational frame rate. Cross-scene dissolves currently require silent scene plans to protect dialogue. Use scene editing for picture/speech overlap.

```json
{
  "schema": "nimo-film/0.1",
  "scenes": [
    {"scene_id": "SC001", "version": 1, "sha256": "HASH_FROM_EDIT_RENDER"},
    {"scene_id": "SC002", "version": 2, "sha256": "HASH_FROM_EDIT_RENDER"}
  ],
  "transition_frames": 0
}
```

```sh
nimo film validate film.json --json
nimo film render film.json --json
```

Film validation rechecks frozen plans, registered source state, rendered movie hashes and timeline records. Film publication creates a new project `compiled/film-vNNN/` directory. Existing `scene render` behavior remains available. Missing/changed sources fail validation. For a partial scene with marked missing-shot slates, use the existing `scene render --allow-partial` workflow.

## Portable filmmaking skill

The separately versioned `nimo-filmmaker` companion package provides complete filmmaking guidance and uses these CLI operations from Codex, Claude Code, OpenCode or another capable harness. It is developed in an ignored companion checkout. Its installer and runtime references ship in that repository. No skill-specific editing engine or proprietary connector is required. Harness permissions, perception capability and remote-transfer consent remain applicable.
