# Nimo Studio v0.1 — Codex Implementation Plan

**Document status:** Implementation specification / initial engineering backlog  
**Product:** Nimo Studio, by Nimo Studios  
**Executable:** `nimo`  
**Implementation:** Rust, native CLI  
**Document revision:** 2026-10-13  
**First production test:** *The Hidden City*, SC001 — Leviathan Departure  
**Primary AI gateway:** OpenRouter, behind replaceable provider interfaces

> **Instruction to Codex:** Implement this document as a working, tested Rust CLI. Prioritize the end-to-end vertical slice over breadth. Do not represent mocked results as actual generated film, do not issue paid API requests during automated tests, and do not silently relax reference approval, privacy, or spending safeguards. Build in milestones, keeping the repository runnable and tests green after each milestone. If an external API's documented contract differs at implementation time, verify against official API documentation, adapt the adapter, and document the difference. No unnecessary questions: choose the reasonable default defined here and document it.

---

## 1. Vision and definition of done

Nimo Studio is an **AI-native filmmaking command-line application**. It takes narrative intent expressed in Markdown, canonical character/vehicle/location assets, and a bounded budget, then delegates routine filmmaking operations to AI agents and deterministic production services. The director chooses story, looks, and approvals; Nimo plans shots, prepares model prompts, submits media jobs, collects outputs, performs preliminary quality checks, and assembles playable review cuts.

**Do not conflate two separate repositories:**

1. **Nimo software repository** — Rust source code, tests, bundled templates, release automation. This produces a standalone native executable called `nimo`.
2. **Film project repositories** — independent, normal Git repositories of Markdown, YAML/TOML, reference images, versioned production manifests and selected media. A film project must remain understandable without Nimo installed. *The Hidden City* is one such project and must never be hardcoded into the application.

### v0.1 success criteria

At the end of the MVP, a user can:

```bash
nimo new demo-movie --template demo --git
cd demo-movie
nimo project validate
nimo scene list
nimo scene show SC001
nimo refs show SC001
nimo scene produce SC001 --dry-run --budget-usd 25
nimo demo render SC001                # synthetic/local test media, zero API spend
nimo scene render SC001               # only if usable selected real/synthetic takes exist
nimo agent
```

And, after configuring OpenRouter, approving real references/voices, and explicitly authorizing a capped purchase:

```bash
nimo scene produce SC001 --budget-usd 50 --max-attempts 2
```

This interactive command must plan/resolve dependencies, show a cost ceiling and get **one explicit spend authorization** before any chargeable calls, execute supported provider jobs, select or flag the best takes, create a review cut where possible, and leave a durable run report. In noninteractive operation it additionally requires `--approve-spend`; a budget number alone is not consent.

**Definition of finished output:** `scenes/<scene>/compiled/review-v001.mp4` is a real, probeable video file assembled from actual completed takes; a report identifies missing shots, approximate costs, unsupported lip-sync, and uncertain continuity. “Successfully submitted a video request” is *not* “successfully produced a finished scene.” The CLI may return a **partial** state with a rough cut, but must not label it final/approved.

**Non-goals for v0.1:** automated feature-film quality; guaranteed identical faces across models; frame-perfect generative control; a native GUI; cloud team collaboration; automatic Git commits/pushes; proprietary 3D character rigs; an advanced NLE; full phoneme-level lip sync; a universal API adapter for every vendor; an always-on hosted service.

---

## 2. UX principles

1. **One-command useful work:** `nimo scene produce SC001` should do meaningful work using project context, not force the user to prompt each shot manually.
2. **Files are the product's memory:** characters, sets, vehicles, wardrobe, voice definitions, scene text and approvals are stored in portable project files. Agents read them rather than asking the director to repeat established facts.
3. **Deterministic scaffolding and orchestration:** Rust assigns IDs, names paths, validates schemas, enforces budgets, tracks jobs, and invokes FFmpeg. AI creates or critiques creative material, never invents an unrecorded asset location.
4. **Director controls canon:** agents may propose; only explicitly approved references, voices, dialogue rewrites and takes become canon.
5. **No silent costs:** dry-runs are always free. A paid run requires a hard USD cap, explicit authorization, and supported pricing estimates; jobs stop when the safe remaining budget is inadequate.
6. **No destructive overwrites:** approved asset versions, takes and renders are immutable. Use new versions or safe atomic replacements for mutable status/index files.
7. **Recoverable production:** ctrl-C, network failures and restarts must not cause duplicate paid submissions or lose remote job IDs.
8. **Provider neutral core:** OpenRouter is the first provider adapter, not part of the film project format.
9. **Honest QA:** a model-generated QA score is advisory, not proof of identity consistency or cinematic quality.
10. **Cross-platform from day one:** macOS, Linux and Windows paths, installers and FFmpeg invocation are first-class.

---

## 3. Technology and crate strategy

Target current stable Rust with `rust-toolchain.toml` pinning a reviewed stable release and an MSRV noted in `README.md`. Maintain a single Cargo workspace with separated modules/crates; avoid premature microservices.

**Suggested libraries** (review current compatibility when implementation begins):

| Concern | Rust choice |
|---|---|
| CLI, help and shell completions | `clap` derive, `clap_complete` |
| Async runtime | `tokio` |
| HTTP + TLS | `reqwest` with `rustls` |
| JSON, TOML, YAML | `serde`, `serde_json`, `toml`, `serde_yaml`/maintained alternative |
| Markdown frontmatter | explicit YAML-frontmatter parser + Markdown preserved as opaque prose |
| Validation/errors | `thiserror`, `anyhow` at application boundary |
| IDs/time/hashes | `uuid`, `chrono`, `sha2`, `hex` |
| Structured events/logging | `tracing`, `tracing-subscriber` |
| Terminal progress/prompt | `indicatif`, `dialoguer`/equivalent |
| Tests | `tempfile`, `assert_cmd`, `predicates`, HTTP mock server such as `wiremock` |
| Media orchestration | spawned `ffmpeg` and `ffprobe` processes; do not write codecs |
| Atomic file updates | temp-file + same-filesystem rename; lock run state with robust OS-compatible file locking |
| Release engineering | `dist` (formerly cargo-dist), GitHub Actions |

Prefer manually typed Rust `reqwest` clients for the few OpenRouter endpoints rather than relying on an unofficial SDK whose media coverage might lag. Define traits so a future direct Runway/Google/Kling adapter is possible. Use secure OS credential storage later; for v0.1 use environment variables or explicitly selected private credential files (never write credentials into a project repository).

### Nimo software repo layout

```text
nimo-studio/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── crates/
│   ├── nimo-cli/            # binary, clap parsing, terminal IO
│   ├── nimo-core/           # project parsing, validation, schemas, IDs, paths
│   ├── nimo-assets/         # asset registration, hashing, approved refs
│   ├── nimo-provider/       # provider traits, capabilities, jobs, OpenRouter
│   ├── nimo-agent/          # bounded tool-calling loop, prompts, context
│   ├── nimo-production/     # scene plans, cost ledger, retries, QC, resumes
│   └── nimo-media/          # FFmpeg, ffprobe, concat, dialogue mix, renders
├── templates/
│   ├── empty/
│   └── demo/                # tiny fictional project; no paid APIs needed
├── tests/
│   ├── fixtures/
│   ├── cli/
│   ├── migration/
│   └── mock_provider/
├── docs/
│   ├── project-format-v0.1.md
│   ├── cli-reference.md
│   ├── agents-and-permissions.md
│   ├── providers.md
│   ├── release.md
│   └── architecture-decisions/
├── .github/workflows/
├── AGENTS.md                # instructions to agents editing Nimo source
├── README.md
└── LICENSE                  # choose explicitly; do not assume
```

Simplify crates into modules if necessary to finish the vertical slice; preserve the interfaces.

---

## 4. Film project format (`nimo-project/0.1`)

The **canonical project marker** for newly created projects is `nimo.toml`; `nimo new` creates it. The earlier supplied *The Hidden City* placeholder archive uses `studio.toml`, a prior proposed schema. v0.1 must **recognize and report this legacy format**, provide a previewable migration, and avoid silently rewriting project files. Details in §15.

### Recommended film repo layout

```text
the-hidden-city/
├── nimo.toml
├── PROJECT.md
├── AGENTS.md
├── .gitignore
├── .gitattributes
├── canon/
│   ├── world.md
│   ├── timeline.md
│   └── visual-style.md
├── characters/
│   ├── jennifer-kimble/
│   │   ├── character.md
│   │   ├── voice.yaml
│   │   └── references/
│   │       ├── manifest.yaml
│   │       ├── candidates/
│   │       └── approved/
│   └── ralph-kimble/
├── vehicles/leviathan/
│   ├── vehicle.md
│   └── references/{manifest.yaml,candidates/,approved/}
├── locations/leviathan-cockpit/
│   ├── location.md
│   └── references/{manifest.yaml,candidates/,approved/}
├── scenes/
│   └── SC001-leviathan-departure/
│       ├── scene.md
│       ├── continuity.md
│       ├── shots/
│       │   ├── SH001.md
│       │   └── SH002.md
│       ├── production/
│       │   ├── selected-takes.yaml
│       │   └── runs/              # Git-track sanitized summary manifests
│       ├── generations/           # video takes; ignored or LFS
│       ├── audio/                 # recordings & generated tracks
│       └── compiled/              # review-v001.mp4, review-v002.mp4...
├── exports/
└── .nimo/
    ├── state/                    # local resumable job state (Git-ignored)
    ├── cache/                    # model registry, generated previews
    ├── staging/                  # temporary upload/download state
    └── logs/                     # sanitized local diagnostics
```

Files inside `characters`, `vehicles`, `locations`, `canon`, `scenes` are authoritative. `.nimo/` is regenerable local operational state except the durable job ledger, which must be recoverable from the sanitized run manifest and remote job IDs. For v0.1, local video files may remain Git-ignored, but Git-tracked manifests must give relative paths, SHA-256, and availability; do not commit large MP4 files to ordinary Git by default. Support Git LFS for intentionally versioned reference images and selected clips, not unbounded raw generations. No implied video sync merely from cloning Markdown.

### Example `nimo.toml`

```toml
schema = "nimo-project/0.1"
id = "the-hidden-city"
title = "The Hidden City"
kind = "series"

[paths]
scenes = "scenes"
characters = "characters"
vehicles = "vehicles"
locations = "locations"
canon = "canon"

[defaults]
framerate = 24
width = 1920
height = 1080
aspect_ratio = "16:9"
language = "en-US"

[production]
reference_policy = "approved-only"
max_parallel_jobs = 2
max_attempts_per_shot = 2
require_approved_voices_for_dialogue = true
require_explicit_spend_approval = true

[providers]
default = "openrouter"
# Actual model slugs live in user config or an optional project preference,
# and MUST be checked against live model discovery before paid use.

[storage]
media_backend = "local"
media_root = "media"

[render]
container = "mp4"
video_codec = "h264"
audio_codec = "aac"
```

Avoid implicit global `default_scene_budget_usd` as authorization. A default budget may be offered in user preferences, but **the CLI still requires explicit consent for paid work**.

### Example `scene.md`

```markdown
---
id: SC001
title: Leviathan Departure
status: draft
characters: [jennifer-kimble, ralph-kimble]
vehicles: [leviathan]
location: leviathan-cockpit
target_duration_seconds: 74
requires_dialogue: true
---
# Leviathan Departure

## Dramatic purpose
Introduce Jenn and Ralph's relationship before the Congo mission.

## Action
Dawn at Kimble Dynamics' airfield. Jenn and Ralph prepare Leviathan for departure.

## Dialogue
**JENN:** I promised myself I would never go down one of your rabbit holes again, but here I am.

## Direction
Warm, intimate, grounded science fiction. Preserve established cockpit layout.

## Hard requirements
- Jenn has blonde hair and wears a Kimble Dynamics flight jacket.
- Ralph has a beard.
- Preserve the script exactly unless the director approves changes.
- Do not depict Leviathan as VTOL.
```

### Example `shots/SH003.md`

```markdown
---
id: SC001-SH003
scene_id: SC001
order: 3
title: Jenn close-up
duration_seconds: 8
status: planned
characters: [jennifer-kimble]
location: leviathan-cockpit
wardrobe:
  jennifer-kimble: flight
requires_dialogue: true
approved_take: null
---
# Jenn close-up

85mm lens impression. Jenn speaks with teasing affection, then grows reflective.
Keep the cockpit seat and sunrise direction consistent with preceding shots.
```

Parse YAML frontmatter strictly, preserve Markdown body byte-for-byte unless an authorized edit is requested, and validate referenced IDs. Unknown noncritical metadata keys are preserved on round-trip; invalid required types cause an actionable diagnostic. A scene directory is found by stable ID prefix; never assume its slug is immutable.

---

## 5. Character, vehicle, location and reference system

Each entity has a Markdown identity document and an explicit reference manifest. Image files are real media assets; Markdown is not itself an image prompt or a remote-upload URL.

**Reference lifecycle:** `candidate → approved → deprecated` (never delete previously approved versions silently). Registration computes SHA-256, MIME, dimensions and provenance; approval records role and immutable version. Candidate images must never be used for paid *canonical* production. Agents can propose approvals, but cannot execute them on their own.

Example `characters/jennifer-kimble/references/manifest.yaml`:

```yaml
schema: nimo-references/0.1
entity_id: jennifer-kimble
assets:
  - id: jenn-face-v001
    role: face-master
    status: approved
    path: approved/jenn-face-v001.png
    sha256: "<sha256 written by the CLI>"
    width: 1024
    height: 1024
    approved_at: "2026-10-13T20:00:00Z"
    source: imported
  - id: jenn-flight-v001
    role: wardrobe-flight
    status: candidate
    path: candidates/jenn-flight-v001.png
    sha256: "<sha256 written by the CLI>"
    source: imported
```

Approved roles used in v0.1: `face-master`, `full-body`, `wardrobe-<name>`, `vehicle-exterior`, `cockpit-interior`, `location-master`, `style-guide`, `first-frame`, `last-frame`. Do **not** require every role for every shot. Exterior aircraft shots need aircraft/location references, not Jenn's face; dialogue close-ups require approved speaker face, wardrobe, set and voice. A shot-specific preflight should produce exact reasons for missing assets and which paid tasks are blocked.

**Reference selection:** use (1) shot-specific pinned versions, otherwise (2) scene wardrobe choices and matching roles, otherwise (3) currently approved defaults. Persist the resolved asset IDs and hashes per generation so changes to a master never retroactively change the meaning of an old take. Provider capability negotiation chooses the allowed number/type of references, potentially creating a **proposed composite first-frame asset** when direct simultaneous first-frame and multiple identity references are not supported. Composites are candidate assets until approved where the scene mandates canon-only references.

**Voice configuration:** `characters/<id>/voice.yaml` contains model preference, stable provider voice ID or approved reference recording path, language, performance style and approval status. A stable voice ID is not proof that a performance will sound identical; generated dialogue is evaluated and logged. Never use an unauthorized real person's voice cloning sample.

---

## 6. CLI command contract

Commands shown below are the **v0.1 public interface**; provide `--help` for every command and reliable output/exit codes. Use one canonical command name and optional aliases only where stated.

### Global grammar

```text
nimo [--project PATH] [--json] [--quiet] [-v|--verbose] <command> ...
nimo --version
nimo --help
```

- `--project PATH`: explicit project root. Otherwise walk upward from working directory until `nimo.toml`; if only `studio.toml` exists, explain migration path.
- `--json`: stable JSON envelope `{ "schema": "nimo-cli-result/0.1", "ok": bool, "data": ..., "errors": [...] }`. Machine-readable data to stdout, diagnostics/progress to stderr. No ANSI in JSON mode.
- `--quiet`: suppress routine progress; never suppress critical errors.
- `--verbose`: sanitized trace details; never print keys, signed URLs, full private tokens or raw reference audio.
- `--dry-run`: for supporting mutating commands, print the operation plan with **no file modifications and no paid API calls**. Cached local reads allowed.
- `--yes`: can skip safe local confirmations; **cannot** grant spending, approval of canon, or deletion permissions.
- If run as `nimo` with an interactive TTY and a project, open the interactive agent; without a TTY print help / a clear error, not a hidden paid action.

### Commands and their expected results

| Command | Significant args | Expected result |
|---|---|---|
| `nimo new NAME` | `--template empty\|demo`, `--git`, `--path PATH`, `--dry-run` | Create isolated project with configuration, sample/empty Markdown and Git-ready files; no API calls. |
| `nimo project validate` | `--strict`, `--json` | Parse project and cross-references; output errors/warnings; never change files. |
| `nimo project migrate` | `--from studio-0.1`, `--apply` | Default is migration preview/diff; `--apply` creates backup and migrates compatible metadata to `nimo.toml`. |
| `nimo project info` | `--json` | Show schema, title, paths, number of scenes/assets and Git state if present. |
| `nimo status` | `--json` | Overall project production status, selected takes, missing refs, outstanding jobs, known spend. |
| `nimo doctor` | `--json` | Check tool version, OS, FFmpeg/ffprobe, config, API credentials presence, local media path and storage readiness. |
| `nimo config show` | `--effective`, `--json` | Show layered nonsecret configuration and source of each setting. |
| `nimo config set KEY VALUE` | `--scope user\|project` | Validate and update safe config keys; never write API keys to Git-tracked config. |
| `nimo models list` | `--kind text\|image\|video\|speech`, `--refresh`, `--json` | Discover/cached catalog, supported params, pricing availability and last refresh time. |
| `nimo models show MODEL_ID` | `--json` | Model capabilities, reference limits, duration/resolution choices and estimate feasibility. |
| `nimo character list` | `--json` | ID, display name, face approval, voice status. |
| `nimo character show ID` | `--json` | Character profile, refs, voice configuration, read-only. |
| `nimo vehicle list` / `show ID` | `--json` | List/show vehicle profiles and references. |
| `nimo location list` / `show ID` | `--json` | List/show locations and references. |
| `nimo refs import FILE` | `--entity-type character\|vehicle\|location`, `--entity ID`, `--role ROLE`, `--candidate` | Copy file safely into candidate library, hash and register; no silent approvals. |
| `nimo refs list ENTITY_ID` | `--json` | Show asset IDs, roles, versions, approval, hashes and missing files. |
| `nimo refs approve ASSET_ID` | `--role ROLE`, `--confirm` | Explicitly approve a registered asset, record version/approval; no agent self-approval. |
| `nimo refs show SCENE_ID` | `--json` | Show resolved per-shot reference dependencies and missing/approved/candidate status. |
| `nimo refs validate SCENE_ID` | `--json` | Verify local file existence/hash and canonical-reference rules. |
| `nimo voice show CHARACTER_ID` | `--json` | Show consent/approval metadata, voice model and ID (not private sample contents). |
| `nimo voice set CHARACTER_ID` | `--model ID`, `--voice ID`, `--reference FILE`, `--approve` | Configure an approved or pending voice; requires explicit human approval for final assignment. |
| `nimo scene list` | `--status`, `--json` | List scene IDs/title/duration/approval state. |
| `nimo scene show SCENE_ID` | `--json` | Show scene prose, cast, shots, blockers and render history. |
| `nimo scene new TITLE` | `--id SCNNN`, `--dry-run` | Create scene folder and Markdown without rewriting other scenes. |
| `nimo scene plan SCENE_ID` | `--model MODEL`, `--dry-run`, `--replace-draft` | Generate or regenerate a proposed shot plan; preserve approved shots. |
| `nimo scene preflight SCENE_ID` | `--video-model`, `--json` | Check reference/voice/capabilities/storage/pricing/render prerequisites. **No paid generation.** |
| `nimo scene produce SCENE_ID` | see §7 | Full bounded production job, potentially completed review video or explicitly partial result. |
| `nimo scene render SCENE_ID` | `--output PATH`, `--allow-partial`, `--open` | Use selected local takes and audio to compile actual MP4 via FFmpeg, versioned by default. |
| `nimo shot list SCENE_ID` | `--json` | List shot IDs, states, durations, selected takes. |
| `nimo shot show SHOT_ID` | `--json` | Show shot specification, resolved refs, generation history and QC. |
| `nimo shot generate SHOT_ID` | `--video-model`, `--budget-usd`, `--max-attempts`, `--approve-spend` | Generate one shot with same guardrails as scene production. |
| `nimo take list SHOT_ID` | `--json` | List candidate takes, media availability and QC. |
| `nimo take select SHOT_ID TAKE_ID` | `--confirm` | Director selects a take, records an immutable selection event and updates mutable pointer. |
| `nimo job list` | `--status`, `--json` | Show local+remote jobs and costs without resubmitting. |
| `nimo job show JOB_ID` | `--json` | Show state, provider ID, timestamps, errors, output paths. |
| `nimo job resume JOB_ID` | `--json` | Recover polling/download, no duplicate paid generation. |
| `nimo job cancel JOB_ID` | `--confirm` | Stop local scheduling/polling; attempt provider cancellation **only if supported**; report possible charges. |
| `nimo costs show` | `--scene ID`, `--json` | Total estimated, reserved, reported actual, unknown costs and per-provider breakdown. |
| `nimo agent` | `--model ID`, `--budget-usd N`, `--json` for single turn | Interactive natural-language agent with typed, bounded tools; no silent paid/canon operations. |
| `nimo agent "INSTRUCTION"` | `--model`, `--budget-usd`, `--approve-spend` | One-shot agent instruction; safe in scripts with explicit authorization rules. |
| `nimo demo render SCENE_ID` | `--output PATH` | Produce **clearly labeled synthetic test footage** through FFmpeg/test media only; zero external API charges. |

**Not v0.1:** `nimo movie render` (full film), `nimo cloud sync`, native editor, GitHub automatic PR submission, remote multiuser collaboration. The names can be reserved, but help must not claim they're implemented.

The requested [native editorial extension](docs/architecture-decisions/0006-native-editorial-and-portable-skill.md) supersedes the original native-editor and film-assembly exclusions with local `nimo media`, `nimo edit` and `nimo film` commands. The companion filmmaking skill is independently versioned and portable across agent harnesses. CLI help and capability reporting must reflect implemented and verified behavior.

### Exit codes

```text
0  Complete success
2  CLI usage / invalid configuration
3  Missing project, scene, entity or requested asset
4  Preflight blocked / missing approved dependency
5  Provider error or retries exhausted
6  Budget/authorization gate blocked
7  Human approval/continuity gate blocked
8  Media render or probe failed
9  Partial result exists (e.g., incomplete review cut)
10 Unexpected internal error; diagnostic event written
130 Interrupted (POSIX convention when appropriate)
```

Machine-readable errors include a stable error `code`, human `message`, `context` object, and optional `suggested_command`. No ambiguous “success” on partial completion.

---

## 7. `nimo scene produce` — flagship workflow

### Syntax

```bash
nimo scene produce SC001 \
  --budget-usd 50 \
  --max-attempts 2 \
  --video-model google/veo-3.1 \
  --planner-model <supported-tool-calling-model> \
  --voice-model <supported-tts-model> \
  --parallel 2
```

Optional flags: `--provider openrouter` (default), `--qc-model`, `--dry-run`, `--skip-dialogue` (marks incomplete), `--no-auto-render`, `--resume RUN_ID`, `--approve-spend` (noninteractive only), `--json`. No default model IDs should be assumed valid forever. If a required model is unspecified, choose only from current compatible discovered models, disclose the selection and pricing before spending; if there is no safe choice, stop with alternatives.

### Required production state machine

```text
created
  → validating → blocked_preflight | ready
  → estimating → blocked_budget | awaiting_approval
  → approved → planning → generating_audio / generating_video
  → evaluating → retrying | selecting
  → assembling → completed | partial | failed
                        ↘ interrupted/recoverable
```

Persist each transition atomically. Track per-shot and per-API-job substates independently. The project state must survive process death between submission and polling.

### Execution sequence

1. **Read/lock snapshot.** Resolve the project, scene, related canon, references and voices. Hash inputs and record format/model selection. Lock this run, not the whole movie repository.
2. **Plan or load shot list.** If `shots/*.md` already exist, use them; otherwise let a planning model produce typed JSON that Rust validates and writes as *proposed* Markdown. Enforce duration, IDs, dialogue lines and shot ordering. Never rewrite approved screenplay dialogue without approval.
3. **Resolve shot-specific assets.** Choose approved versions, check hashes, choose input mode per video model. Generate candidate keyframes if necessary *only with authorized spend*; label new images candidates and handle the approval requirement explicitly.
4. **Preflight.** Validate required masters, voices, media upload mechanism, models, compatible input parameters, FFmpeg, disk space and price bounds. Show exact blockers. Purely local preflight must be free.
5. **Estimate/quote.** Calculate per-video-job and per-voice-job maximum known charge from discovered current pricing; include planner/QC text budget and contingency. Reserve worst-case costs for queued jobs. Block when unknown/unbounded. Show the estimate vs hard cap.
6. **Authorize.** Interactive: ask once for a specific capped plan; noninteractive: require `--approve-spend`. Record local consent event and plan hash. Consent is invalid if the plan materially changes.
7. **Produce voices.** For dialog shots, generate audio from approved speaker voice configurations, save audio plus a transcript and timing metadata if returned. No random voice substitution. If native audio is explicitly selected, warn that provider may vary voice/wording and mark dialogue fidelity to be checked.
8. **Generate shots.** Select compatible model/reference mode; build model-specific prompts from typed shot data and canon, submit asynchronous OpenRouter video jobs, persist remote ID immediately, poll with backoff, download atomically, `ffprobe`, hash, record exact request (secrets/temporary URLs redacted), output and usage.
9. **Run preliminary QC.** Structural checks (decodable, dimensions, length, audio, files); optional sampled-frame vision review for wardrobe/face/set/composition; scripted word check where feasible. Store evidence/confidence and warnings, not false guarantees.
10. **Retry selectively.** Replan or retry only weak shots; cap by both per-shot attempts and remaining reserved budget. Never retrigger a pending remote job after timeout without first checking its persisted ID.
11. **Select takes.** Choose provisional highest-scoring candidate with transparent rubric; approved takes stay pinned. New selections are *provisional* until director approval.
12. **Render.** Normalize clips to configured FPS/resolution, arrange in shot order, combine dialog and available audio, create versioned real MP4 and an inspection report. Treat dub alignment as approximate; if lip sync is unsupported, flag clearly.
13. **Finalize ledger.** Record actual provider-reported usage where available, remaining uncertain costs, outputs, warnings, blocked items and next actions. Exit `0` for complete review cut, `9` for partial, or a defined error code.

### Expected illustrative terminal output

```text
$ nimo scene produce SC001 --budget-usd 50
Nimo Studio / The Hidden City / SC001
✓ Scene parsed: 10 planned shots
✓ Reference scan: 7 resolved, 3 blocked
! Jenn face exists only as candidate — master approval required
! Ralph approved face missing
! Leviathan cockpit reference missing
! Approved actor voices missing

Result: BLOCKED_PREFLIGHT
Paid jobs: 0   Estimated charge: $0.00
Try: nimo refs show SC001
```

For a ready scene, print queued/complete/failed shot counts, actual/estimated USD, video durations, live provider IDs (not access tokens), progress, and an explicit render file path.

**Special case:** a cinematic image generator may not supply the intended perfect combined scene frame; the system may propose a keyframe composition, but should never claim multiple character identity constraints have been satisfied by a model merely because it accepted reference images.

---

## 8. OpenRouter integration: required endpoints and behaviors

Implement a `Provider` abstraction with capability discovery, pricing estimate, chat, image generation, speech synthesis, video submit/poll/download, and usage retrieval. The first concrete adapter is `OpenRouterProvider`.

**Official endpoints to verify during implementation:**

```text
GET  https://openrouter.ai/api/v1/videos/models
POST https://openrouter.ai/api/v1/videos
GET  https://openrouter.ai/api/v1/videos/{job_id}
GET  https://openrouter.ai/api/v1/videos/{job_id}/content?index=0
GET  https://openrouter.ai/api/v1/images/models
POST https://openrouter.ai/api/v1/images
GET  https://openrouter.ai/api/v1/models?output_modalities=speech
POST https://openrouter.ai/api/v1/audio/speech
POST https://openrouter.ai/api/v1/chat/completions
```

- Use `Authorization: Bearer $OPENROUTER_API_KEY` over TLS. Support user-defined `OPENROUTER_BASE_URL` **only** for testing/mock servers or explicitly trusted endpoints; do not transmit credentials to arbitrary hosts automatically.
- Video generation is async. A `202 Accepted` with an ID is only job submission. Persist ID then poll; on completion download content. Handle failures, cancellation if supported, rate limits, temporary errors, backoff and bounded timeouts. Preserve jobs across restarts.
- Check model-specific supported durations, resolutions, aspect ratios, first/last frame support, references, audio and pricing **from discovery**, rather than maintaining a hardcoded "every video model accepts all settings" map.
- The OpenRouter video API supports `frame_images` for first/last frames and `input_references` for reference-guided output; when both are set, the API treats the request as frame-guided. **Choose one intentional mode** per shot, report compromises, and create precomposed inputs when needed.
- Image generation returns media that must be decoded/validated/saved under a candidate asset record; never auto-approve generated faces or vehicle master designs.
- Speech responses are raw audio bytes; `voice`, `instructions` and cloning references are model-specific. Check support before use; only provide consented recordings.
- For LLM agent calls use tool/function-calling through chat completions, JSON-schema validation and deterministic local execution. Unsupported tool-calling models cannot be selected as the interactive director unless they can meet the contract.
- Live model prices and capabilities are volatile; avoid embedding the illustrative prices from old chats in code. Store model discovery snapshots with timestamp and update before paid generation. If provider pricing is unknown or usage cannot be conservatively bounded, refuse unattended paid generation.

### Local asset → provider input staging

**This is a first-class task, not a hidden assumption.** `references/approved/foo.png` is a local filename; remote generation endpoints may require an HTTPS URL or supported encoded image. Implement `AssetStager`:

1. Check whether the specific endpoint/provider accepts data URLs or inline bytes (verify via official docs and an optional low-risk test).
2. If supported, use the documented inline representation, subject to provider size limits.
3. Otherwise stage the asset to a **private, configured object store with short-lived signed HTTPS URLs** and validated HTTPS endpoints; never use a public bucket by default. For initial development, a mock staging backend exercises this flow without uploading anything.
4. Cache identical uploads by SHA-256 for that run, expire staging URLs, and never store signed URLs in Git-tracked files.
5. If no verified upload path exists, stop preflight with `ASSET_STAGING_UNAVAILABLE`; do not submit image-free generation while claiming character fidelity.

This adapter is required for live approved-reference production, even if the demo path needs no remote staging.

### Provider traits (conceptual Rust signatures)

```rust
#[async_trait::async_trait]
pub trait ModelProvider: Send + Sync {
    async fn list_models(&self, kind: ModelKind) -> Result<Vec<ModelCaps>>;
    async fn chat(&self, request: ChatRequest) -> Result<ChatResponse>;
    async fn generate_image(&self, request: ImageRequest) -> Result<ImageResult>;
    async fn synthesize_speech(&self, request: SpeechRequest) -> Result<AudioResult>;
    async fn submit_video(&self, request: VideoRequest) -> Result<RemoteJob>;
    async fn poll_video(&self, remote_id: &str) -> Result<RemoteStatus>;
    async fn download_video(&self, remote_id: &str, target: &Path) -> Result<VideoArtifact>;
}
```

Real signatures may differ; keep production logic independent of OpenRouter JSON structure. Implement `MockProvider` with configurable delayed completions, failures, price, and synthetic decodable outputs.

---

## 9. AI director and specialized agents

In v0.1, implement **one bounded director agent** and a small set of internal task prompts (`planner`, `prompt-writer`, `continuity-reviewer`, `take-ranker`). They do not need to be separate always-running services or separate proprietary model subscriptions. Use the same `ModelProvider::chat` path with role/task configuration.

### Interactive experience

```text
$ nimo
Nimo Studio — The Hidden City
Scene: SC001 / Leviathan Departure

You > Plan a stronger opening and preserve Jenn's existing dialogue.
Director > Proposed 2 new shots and updated 3 camera directions.
           Canon changes: none.
           Paid calls: none (the planning LLM may have token cost if remote).
           Review changes? [yes/no]

You > Produce SC001. Don't spend more than $50.
Director > Preflight found missing approved voice and aircraft references.
           Nothing charged for video generation.
```

Note: remote LLM planning **can** cost money. When agent mode uses paid inference, treat it as paid and require an explicit bounded agent-session budget or a configured, separately authorized spending allowance. “No video generation” is not “no API charges.”

### Tools allowed to agent

Read-only: `project_info`, `read_scene`, `list_scenes`, `read_character`, `read_vehicle`, `list_assets`, `resolve_references`, `inspect_job`, `inspect_costs`, `validate_project`.

Safe proposed mutations: `propose_scene`, `propose_shots`, `propose_script_edit`, `write_draft_scene`, `create_candidate_asset`, `propose_take_selection`, `render_selected_local_takes`.

Privileged, explicit authorization: `approve_reference`, `approve_voice`, `change_approved_dialogue`, `approve_take`, `start_paid_production`, `delete_asset`, `run_external_command`, `push_git`. **Do not expose unrestricted shell execution to the agent in v0.1; keep last two actions unavailable.** A model cannot manufacture user approval by calling its own approval tool.

Implement input schemas, tool call cap per turn (e.g. 12), max tokens, timeout, recursion limit, path sandbox to project root, and before/after diffs for file changes. Store conversations in `.nimo/state/agent-sessions/` locally. Allow long-running agent steps to save resumable work without requiring a background daemon.

**Context assembly:** root project config + `PROJECT.md` + scene + relevant linked characters/vehicles/locations + canon relevant to the shot + approved reference manifest summaries. Never indiscriminately send the entire film repository, full-resolution image archive, secrets, or generated media to the LLM.

**No silent canon rewrites:** approved dialogue and canon changes require a proposed patch and explicit director acceptance, tracked as ordinary file diffs. Suggestions/QA are not canon.

---

## 10. Voice, acting and lip-sync policy

Support two dialogue modes:

1. **Default / controlled dialogue:** generate approved-character TTS audio from exact script; assemble onto footage using deterministic shot timelines. This gives better voice and wording control, but does **not** automatically guarantee visible mouth motion matches sound.
2. **Optional experimental native-audio video:** on a model that supports audio, ask it to speak the script. Mark voice identity and word accuracy as *unverified* unless checked, and do not silently replace a locked actor voice.

For v0.1, generate dialogue clips per speaking turn (or compatible multi-speaker request), save audio with transcript, speaker ID, model/voice ID, timestamps or estimated timing. Use loudness normalization and deterministic timeline alignment. The rendered scene must report `lip_sync: not_verified` unless a verified separate lip-sync API/performance adapter is actually used and quality-checked.

**Explicitly defer** automated performance-transfer and specialized lip-sync providers (Runway Act-Two, Sync, etc.) to later v0.x adapters. Provide a trait extension point `PerformanceAdapter` but no fake CLI claims. If an LLM suggests exact emotional facial acting that the API cannot control, record it as direction/QA criterion rather than asserting control.

---

## 11. Media assembly and FFmpeg

Create a `MediaEngine` wrapper around `ffprobe`/`ffmpeg`, discovered with `nimo doctor`. Use `std::process::Command`/Tokio process args, never interpolate filenames in a shell. Errors include exit status and sanitized stderr.

**Render algorithm:**

1. Read `shots` ordered by `order`, load each selected take (`production/selected-takes.yaml`).
2. Verify file existence and SHA-256; inspect audio/video streams, duration, FPS, dimensions using `ffprobe` JSON.
3. Normalize to one output resolution, FPS, pixel format, codec, and audio sample rate; trim/pad **only when requested or documented**, avoid silent tempo changes.
4. Concatenate on a continuous timeline in scene order. Preserve configured shot durations or report drift/truncation. Build a deterministic shot timing manifest (`timeline.json`).
5. Mix approved dialogue into timeline, optionally source sound/ambient track if present and authorized; avoid clipping, report unsynchronized performance.
6. Export to a temporary path, probe output, compute SHA-256, atomic rename as `review-vNNN.mp4`; do not overwrite previous renders.
7. Write `compiled/review-vNNN.manifest.json` including ordered take IDs/hashes, precise start/end time, audio tracks, FFmpeg command parameters, output hash and warnings.

**Render policy:** absent footage → fail with missing shot list, unless `--allow-partial` is provided. For `--allow-partial`, produce a clearly labeled review cut containing a visually marked missing-shot slate, never silently pretend it was generated. `nimo demo render` intentionally makes obvious synthetic test clips (e.g., solid backgrounds with `TEST FIXTURE / SH001` overlays) to verify the pipeline; test footage must not be mistaken for actual film.

FFmpeg must be detected; it may be installed by the user or bundled later with license review. A v0.1 executable can depend on external FFmpeg but `doctor` must explain exactly how to satisfy the dependency. Never bundle a binary without a license/compliance review.

---

## 12. Quality review and retry system

Implement **objective checks first**, optional AI subjective analysis second:

- Output bytes present and nonzero; valid decodable video and expected dimensions/format.
- Media length within declared tolerance of intended shot duration.
- Audio presence matches requested modality (and dialogue track exists when required).
- Reference assets haven't changed since request and provenance was recorded.
- Preliminary sampled-frame comparison of face/wardrobe/aircraft and shot direction, only if a vision-capable model is explicitly configured and paid QA is authorized.
- Script-preservation checks on generated speech when a speech-recognition option exists; do not claim accuracy from text prompts alone.

Example QC manifest:

```json
{
  "schema": "nimo-qc/0.1",
  "shot_id": "SC001-SH003",
  "take_id": "take-002",
  "checks": {
    "decodable": "pass",
    "duration": "pass",
    "face_consistency": "uncertain",
    "dialogue_wording": "not_tested",
    "lip_sync": "not_verified"
  },
  "score": 0.67,
  "selection": "provisional",
  "warnings": ["Human face review recommended"]
}
```

Do not reduce all quality signals to one overconfident number. A high subjective score cannot bypass a failed decode, unapproved master or missing dialogue. Ranking heuristics should favor valid media, approved references and lower-risk takes. Retry only when a correctable shortcoming exists, with a bounded rewrite attempt and cost reservation.

---

## 13. Money, retries, state and reliable operations

### Hard budget contract

- A paid operation needs a positive explicit `--budget-usd` (or explicit agent-session authorization) and interactive confirmation/noninteractive `--approve-spend`.
- Ledger states per operation: `estimated_max`, `reserved`, `submitted`, `provider_reported_actual`, `unknown`, `reconciled`. Use decimal-safe arithmetic (`rust_decimal` or integer micros), never floating-point dollars for enforcement.
- Before submitting the next API request, reserve a conservative maximum from current model pricing and selected duration/tokens. If bound cannot be computed, block unattended chargeable work rather than guessing.
- Include agent planning calls, TTS, image generation, video, QA and retries under the same capped run. Reserve active in-flight jobs; do not reuse that reservation until reconciled or confirmed failed/no-charge.
- When an API returns usage/price, reconcile it; if provider actual exceeds estimate, stop immediately, flag the overrun, do not claim external billing guarantees. A local cap cannot claw back a charge after provider acceptance.
- Expose `nimo costs show --scene SC001` and attach cost details to production report. No auto-top-ups, no hidden fallback to more expensive models, no auto-paid retries without remaining budget.

### Retries and idempotency

- Save local run ID, submission intent hash and operation record **before** a paid request; immediately persist provider job ID on success.
- If the HTTP request times out after submission and no provider ID was returned, mark `submission_uncertain`. Do **not** blindly resubmit and risk double charging. Surface recovery steps and attempt safe provider lookup only if API supports it.
- Polling and download retry on transient network failures with capped exponential backoff and jitter; API `429` respects retry hints. Do not create a new generation when polling fails.
- A restart may resume active job IDs and download outputs; it must not rerun complete jobs, recreate approved takes or spend extra budget without a fresh consent scope.
- `cancel` means stop local work; remote provider may still complete/bill. Report that distinction.
- Make file writes atomic and use per-run lock, so two processes can't charge and mutate the same run concurrently.

### State example

```json
{
  "schema": "nimo-run/0.1",
  "run_id": "run-20261013-uuid",
  "project_id": "the-hidden-city",
  "scene_id": "SC001",
  "state": "generating_video",
  "budget_usd": "50.00",
  "reserved_usd": "12.00",
  "reported_actual_usd": "4.20",
  "jobs": [{
    "shot_id": "SC001-SH001",
    "provider": "openrouter",
    "remote_id": "provider-job-id",
    "state": "pending",
    "attempt": 1
  }]
}
```

Persistent state is a full run ledger. Git-tracked `production/runs/<run-id>.json` may contain a **sanitized snapshot** of the completion/partial result (without private signed URLs or internal credentials), while `.nimo/state/` holds active operational state.

---

## 14. CLI output, error handling and validation details

- Use `clap` with comprehensive help, sample commands, aliases only where intended, and completions generated at release.
- Text mode progress is pleasant, readable, and no more verbose than necessary. Non-TTY mode uses stable line events; `--json` prints only a final JSON result (optional `--events-jsonl` can stream per-event JSON on stderr).
- All entity/scene IDs are canonical, case normalized as specified; scene ID pattern `SC[0-9]{3,}`; shot ID `SC[0-9]{3,}-SH[0-9]{3,}`; human slugs must not be trusted as IDs.
- Validate duplicate scene IDs, missing frontmatter, malformed YAML/TOML, broken references, case collisions on Windows/macOS, path traversal/symlink escapes, missing files, stale approved hashes, invalid status transitions and bad config values.
- Validation distinguishes `ERROR` (cannot continue), `WARNING` (usable but imperfect), and `INFO` (advisory). JSON diagnostics have file path/line where available and remediation hint.
- `project validate --strict` treats warnings as exit-nonzero (document exact code), without changing files.
- Use path-safe normalization, hash imported bytes, reject `../` outside project root, and prevent accidental overwrite. Don't require Git to be installed for project reading or production.
- `--json` schema test fixtures prevent accidental backwards-incompatible changes.

---

## 15. Compatibility with existing *The Hidden City* placeholder

The previously supplied ZIP, `the-hidden-city-studio-placeholder.zip`, is a test fixture, not Nimo source. The archive's key characteristics:

- Root is `the-hidden-city/` and **marker is `studio.toml`**, not `nimo.toml`.
- Existing structured scene: `scenes/SC001-leviathan-departure/scene.md`, shot files `shots/SH001.md` through `SH010.md`, `continuity.md`, `production.yaml`, `shots.md`.
- SC002 exists as another planned scene.
- Jennifer's candidate reference PNGs are present; **no approved master Jenn face** exists in the supplied folder, and Ralph/Leviathan reference sets remain incomplete.
- Scene explicitly requires fixed voices and **must be blocked** for paid canon production when voices or required reference masters are missing.

**Required behavior:**

```bash
cd the-hidden-city
nimo project validate
# Detects legacy studio.toml; prints migration guidance.

nimo project migrate --from studio-0.1
# Preview old→new keys and show a backup/diff plan; does not modify files.

nimo project migrate --from studio-0.1 --apply
# Writes nimo.toml; archives original to a safe backup filename;
# normalizes known fields, preserves unknown metadata when possible.

nimo scene preflight SC001
# BLOCKED_PREFLIGHT; exact unapproved/missing refs and voice list; $0 media spend.
```

Migration handles `format_version`, `project_id`, `title`, path names, video settings, production settings and local storage; preserves existing `scene.md`, shot files and `production.yaml` until explicitly migrated. It must not rewrite prose. If any legacy field cannot map safely, produce a warning and retain it in an extension/backup rather than discard it.

Add ZIP-based read-only/migration fixture tests. Never ship private film images as part of Nimo's public software or bundled demo template.

---

## 16. Demo scaffold required for reproducible testing

`nimo new test-film --template demo --git` should create a **public-domain/original fictional example project** unrelated to *The Hidden City*, with at least:

- 2 fictional character profiles and 1 vehicle or notable object;
- 1-2 locations, a world/style note, a basic screenplay premise;
- 2 scenes, 3-5 shots each, with cross-linked IDs;
- generated local placeholder PNG/SVG reference images or tiny bundled licensed fixtures, explicitly labeled test assets;
- a complete voice configuration marked as synthetic test-only (not claiming it is a live model voice);
- standard `.gitignore`, `.gitattributes`, `PROJECT.md`, `AGENTS.md`, `README.md` and `nimo.toml`;
- no real API key, no user-specific creative IP, no binary movie uploaded by default.

`nimo demo render SC001` creates intentionally obvious synthetic clips via local FFmpeg, selects them only as **demo** takes, renders a playable MP4, and writes `fixture: true` in every generated manifest. This validates scaffold → parse → select → render → report entirely offline. It must not claim footage was AI-generated.

Scaffold templates ship **inside the Nimo application release** and declare a template format version. Add a snapshot test to prevent accidental template drift. `--git` initializes a repository when Git is installed; if missing, explain it gracefully and leave the valid scaffold intact.

---

## 17. Config layering, security and rights

Config precedence, highest first: CLI flags → environment variables → user settings → `nimo.toml` project preferences → built-in defaults. Store **secrets only in environment variables or explicitly selected private credential files** for v0.1 (`OPENROUTER_API_KEY`), never inside `nimo.toml`, `AGENTS.md`, Git history, or log messages. Future OS keychain support can be added behind `SecretStore`.

The [explicit credential-file update](docs/architecture-decisions/0005-explicit-credential-files.md) also permits private credential-only files outside film repositories. Select one with `--env-file PATH` or remember its absolute path in user settings with `nimo auth env-file set PATH`. Existing shell variables win; selected file values fill missing variables before the runtime starts. Never discover `.env` automatically or store its contents in ordinary configuration. The environment-based provider interface and all authorization gates remain in force.

- Sanitize logs, provider errors, headers, redirects, signed staging URLs, and subprocess output before persistence.
- Project assets and screenplay may be valuable unpublished IP. Before a remote model/upload is used, show provider and data egress notice, honor opted-out providers and model data-policy restrictions, and avoid sending unrelated files.
- OpenRouter's asynchronous video generation is **not ZDR eligible** according to its documentation: disclose this in `nimo doctor` and first paid production consent, not buried in a legal page.
- Download remote media only from the documented provider content endpoint or validated allowlisted signed host; protect against SSRF, malicious redirects, oversized downloads and path traversal in archive/file names.
- Use request/read timeouts, maximum output file sizes where feasible, and safe cleanup of staging assets. Do not expose local private content to a generic arbitrary URL supplied by an LLM.
- Store actor likeness and voice provenance; include an explicit consent/rights field for imported real-person identity/voice assets. For original fictional character images, still record origin/model where known.
- No blanket web browsing, shell execution, git push or automatic software installation from the filmmaking agent.

---

## 18. Git semantics and media strategy

- **Projects are optional Git repositories; Nimo is Git-aware but Git-independent.** All meaningful Markdown edits remain ordinary diffs. Nimo must not force auto-commits.
- `.gitignore` excludes `.nimo/`, temp downloads, raw generated video/audio by default, caches, secrets and local storage config. Do not ignore `scene.md`, `shots/`, reference manifests, `production/selected-takes.yaml`, or sanitized run reports.
- `.gitattributes` may use Git LFS for approved images and intentionally committed selected videos; `nimo doctor` should detect missing LFS pointers if relevant, but Git LFS is not mandatory for normal editing.
- Stable media references are relative paths with hashes. If a collaborator cloned metadata without video bytes, report `media_missing` rather than inventing takes.
- New review renders are versioned (`review-v001.mp4`, `review-v002.mp4`); old renders remain immutable unless director intentionally prunes them outside v0.1.
- Version/migrate the **project format**, not the application binary, independently. Reject unsupported future major schemas with a clear message rather than corrupting them.

---

## 19. Testing strategy: mandatory tiers

### Tier A — offline unit and integration tests (CI, always free)

- Parse valid/invalid frontmatter and TOML; ensure Markdown body preservation.
- Create `empty` and `demo` project, validate and list scenes/entities.
- Import/hash/register candidate; approve with human-confirm path; block agent self-approval.
- Resolve role-specific refs; ensure an exterior shot doesn't unnecessarily require a face.
- Show exactly why *The Hidden City* SC001 preflight is blocked.
- Preview/apply migration and compare preserved content/hashes.
- Check all CLI `--json` schemas and exit codes.
- Mock OpenRouter video submit/poll/download; simulate success, 400, 401, 402, 429, 500, timeout, partial output, corrupt MP4, expired URLs.
- Crash/resume at the boundary **after remote submission**; verify no duplicate chargeable request.
- Budget exhaustion before submit, mid-run reservation, cost reconciliation, in-flight cancellation caveat.
- `nimo demo render` produces a real MP4 when FFmpeg is available; probe output and verify synthetic marker.
- Asset path traversal/symlink, secret redaction, concurrent-run locking and case-sensitivity checks.

### Tier B — local executable smoke suite (pre-release)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release

./target/release/nimo new smoke --template demo --git
./target/release/nimo --project smoke project validate
./target/release/nimo --project smoke scene list --json
./target/release/nimo --project smoke scene preflight SC001 --json
./target/release/nimo --project smoke demo render SC001
./target/release/nimo --project smoke scene render SC001
```

The smoke script should run from any checkout path and on at least one CI OS. Add Windows/macOS smoke runs as the command set stabilizes.

### Tier C — optional live-provider canary (manual opt-in only)

Requires a real API key, a confirmed supported model, staged permitted references and a small explicit budget. Generate one short shot first, then one synthetic-voice dialogue experiment, then one multi-shot scene. Record provider response schema, exact pricing and real results. Never schedule live tests in a public CI build or spend without explicit consent.

### Objective acceptance tests

- 100% of clean demo scaffolds validate offline; no network required.
- Invalid references always prevent corresponding paid shot submissions.
- A ctrl-C/restart preserves remote job identity and does not duplicate an acknowledged submission.
- Budget consent and accounting apply to language, voice, image, video and QC calls.
- Every successful `scene render` creates a real decodable MP4 with versioned manifest; failures never create fake final video files.
- The example *The Hidden City* scene blocks paid production until real approved refs and voices exist.
- No test with mocked/synthetic media labels those results as actual AI-generated live provider outputs.

---

## 20. Implementation milestones and order of work

### M0 — Repository bootstrap

- [ ] Initialize Rust workspace, binary name `nimo`, toolchain, formatting/lint/test baseline.
- [ ] Add clear separation of app repository and project repositories.
- [ ] Implement CLI root/help/version and structured exit/error/json output.
- [ ] Create initial docs and `AGENTS.md` for Codex contributors.

**Gate:** `cargo test --workspace` and `nimo --help` pass on developer machine.

### M1 — Project format and offline scaffolding

- [ ] Implement `nimo.toml`, project-root discovery, Markdown frontmatter and ID validation.
- [ ] Build `nimo new --template empty|demo [--git]`.
- [ ] Implement `project validate/info`, `scene list/show`, `character/vehicle/location list/show`, `status`.
- [ ] Add **legacy `studio.toml` detection + migration preview/apply**.

**Gate:** zero-API demo and legacy fixture tests pass.

### M2 — Asset library and approvals

- [ ] Implement role-based reference manifests, candidate import, SHA-256/dimension extraction.
- [ ] Implement refs list/show/validate/approve with immutable versioning and explicit consent.
- [ ] Implement voice settings/approval and shot-specific preflight.

**Gate:** SC001 is blocked for exactly the correct missing items; no accidental remote use of candidate images.

### M3 — Media operations and synthetic end-to-end

- [ ] Implement `doctor`, FFmpeg/ffprobe discovery, probe/normalize/concat, dialogue mix and report.
- [ ] Implement `nimo demo render SC001`, selected takes, versioned outputs, compiled manifest.
- [ ] Implement local run/job state schema and interruption-safe updates.

**Gate:** `nimo new demo-film --template demo && nimo demo render SC001` yields a genuine probeable MP4 offline.

### M4 — OpenRouter adapter and model discovery

- [ ] Implement model discovery (video/image/speech/text), capabilities and caching.
- [ ] Implement typed chat/tool-calling, image generation, TTS bytes and async video client.
- [ ] Implement private asset staging or verified inline media path.
- [ ] Implement robust mock HTTP tests, status/resume/download, idempotency guard and sanitization.

**Gate:** complete provider API lifecycle works against mocks; no paid calls on CI.

### M5 — Autonomous production pipeline

- [ ] Implement typed shot planner and prompt assembler using relevant canon only.
- [ ] Implement preflight → estimate → authorize → audio/video generation → QC → selected takes → render.
- [ ] Implement strict cost reservations, unknown-cost blocking, retry caps, partial status and reports.
- [ ] Add scene/shot production commands, costs and job inspection/resume.

**Gate:** mock provider can produce a complete review cut; blocker/error paths give actionable reports.

### M6 — Interactive director agent

- [ ] Implement `nimo` interactive REPL and `nimo agent "instruction"` one-shot mode.
- [ ] Expose narrow typed read, proposal, production and status tools with permissions.
- [ ] Add session audit history, context budgeting, tool-loop limits and previewable diffs.

**Gate:** agent can create a proposed scene/shot plan and direct a mocked production without auto-approving canon or exceeding budget.

### M7 — Packaging, docs, release and canary

- [ ] GitHub Actions matrix: fmt, clippy, unit/integration/smoke tests across macOS/Linux/Windows.
- [ ] Use `dist` to create platform-specific signed/checksummed release artifacts as supported; document signing/notarization tasks for public launch.
- [ ] Publish executable release archives; Homebrew/WinGet manifests are a **follow-up**, unless trivial after release pipeline.
- [ ] Write installation, project format, API credential, privacy, FFmpeg, costs, Git/media and troubleshooting docs.
- [ ] Perform **one opt-in live-provider canary** and attach honest results to release notes.

**Gate:** clean machine without Rust toolchain can install and run a precompiled `nimo` binary (with FFmpeg separately documented if not bundled).

**Working rule for Codex:** At the end of each milestone, run format/lint/tests; summarize changes, commands implemented, tests run, known gaps, and next milestone. Do not jump into a GUI or exotic multi-agent framework before the first end-to-end mocked scene compiles.

---

## 21. Sample full workflow for a film director

```bash
# Install a precompiled Nimo CLI (distribution method finalized during M7).
nimo --version

# Create an entirely independent Git-ready film project.
nimo new "Example Film" --template demo --git
cd example-film

# Understand available story, shots and reference assets.
nimo project validate
nimo scene list
nimo scene show SC001
nimo refs show SC001

# Generate a zero-cost, test-only local video assembly.
nimo demo render SC001
nimo scene render SC001

# Configure a real film project and approve refs and actors' voices.
nimo refs import ~/assets/hero.png \
  --entity-type character --entity hero --role face-master --candidate
nimo refs list hero
nimo refs approve <returned-asset-id> --role face-master --confirm
nimo voice set hero --model <supported-model> --voice <approved-voice-id> --approve

# Inspect current provider capabilities and budget before purchase.
nimo doctor
nimo models list --kind video --refresh
nimo scene preflight SC001
nimo scene produce SC001 --dry-run --budget-usd 50

# Explicitly begin bounded generation (interactive confirmation).
nimo scene produce SC001 --budget-usd 50 --max-attempts 2

# If interrupted or some outputs are missing:
nimo job list
nimo job resume <job-id>
nimo costs show --scene SC001

# Pick a preferred alternate, reassemble and preserve all versions.
nimo take list SC001-SH003
nimo take select SC001-SH003 <take-id> --confirm
nimo scene render SC001

# Higher-level direction using established canon:
nimo agent
# > Fix the cockpit continuity warning in SC001, but don't change dialogue.
```

All example model and asset placeholders are deliberate. The software must resolve real IDs through registered assets and model discovery; it must not assume fixed remote model identifiers will remain available forever.

---

## 22. Engineering decisions and deferred work

**Decisions fixed for v0.1**

- Rust single native executable `nimo`.
- Nimo Studio is generic; Nimo Studios' *The Hidden City* remains a separate proprietary project.
- Film projects are Git-friendly Markdown-first repositories with structured frontmatter and versioned media manifests.
- `nimo.toml` is the new marker; older `studio.toml` is migration input.
- OpenRouter first through a provider-neutral trait; models discovered at runtime.
- A developer can test everything offline using demo scaffolding, fake providers and synthetic FFmpeg media.
- Approved character/vehicle/location reference images and voice definitions are hard requirements for corresponding canonical shots.
- Director approval before canon changes; explicit per-run money authorization.
- FFmpeg assembles review cuts; video quality remains model-dependent.

**Deferred until after the MVP proves itself**

- Dedicated lip-sync/performance-transfer adapters with proven support for exact audio.
- Direct Veo/Kling/Runway connectors for controls not exposed by OpenRouter.
- Automatic shot-to-shot continuity repair with inpainting/edit-video features.
- Collaborative agent branches/GitHub pull requests and cloud media sync.
- Distributed worker fleet, always-on queues, hosted dashboard, Tauri GUI.
- Film-level render orchestration, NLE timeline exports and advanced sound mastering.
- User-facing commercial distribution through Homebrew/WinGet/self-update.

### Explicit risks and required honesty

| Risk | v0.1 mitigation |
|---|---|
| Generated faces/vehicles drift | Approved refs, per-shot manifests, QC warnings, selective retries; no guarantee of consistency. |
| APIs differ across models | Live capability discovery, clear unsupported-feature errors, provider-neutral adapters. |
| First/last frames conflict with identity refs | Explicit input-mode selection and optional precomposed reference frame. |
| Audio and mouth movements do not match | TTS-first dialogue, transparent `lip_sync: not_verified` and optional future specialist adapters. |
| Costs exceed estimates | Conservative reservations, spend consent and immediate stop on uncertainty; acknowledge provider post-charge limitations. |
| Job submitted but response lost | `submission_uncertain`, no blind paid retry; remote lookup if supported. |
| Unapproved art enters canon | Immutable approvals and gate; no agent approval privileges. |
| Git repositories grow too large | Git-tracked manifests, ignored transient media, Git LFS for selected assets. |
| Private scripts/assets leave the machine | Disclosure, least necessary uploads, private staging and explicit provider controls. |
| Legacy placeholder doesn't match new format | Migration preview/apply, fixture tests, non-destructive warnings. |

---

## 23. Source references for API-specific implementation

Always re-check these official docs against current behavior before shipping; API contracts can change.

- OpenRouter video generation overview: https://openrouter.ai/docs/guides/overview/multimodal/video-generation
- OpenRouter video create API: https://openrouter.ai/docs/api/api-reference/video-generation/create-videos
- OpenRouter video model discovery: https://openrouter.ai/docs/api/api-reference/video-generation/list-videos-models
- OpenRouter image generation overview: https://openrouter.ai/blog/tutorials/image-generation/
- OpenRouter image models: https://openrouter.ai/docs/api/api-reference/images/list-image-models
- OpenRouter text-to-speech: https://openrouter.ai/docs/guides/overview/multimodal/tts
- OpenRouter tool/function calling: https://openrouter.ai/docs/guides/features/tool-calling
- `clap` derive: https://docs.rs/clap/latest/clap/_derive/
- `dist` release tooling: https://axodotdev.github.io/cargo-dist/book/introduction.html
- FFmpeg documentation: https://ffmpeg.org/documentation.html

---

## 24. Copy/paste kickoff request for Codex

> Build **Nimo Studio v0.1**, a cross-platform native Rust CLI named `nimo`, by following `NIMO_STUDIO_V0.1_IMPLEMENTATION_PLAN.md` in the repository. Keep Nimo source code separate from film-project repositories. Implement **M0 and M1 first**, including `nimo new --template demo --git`, `nimo.toml` and frontmatter parsing, the CLI help and JSON result contract, project validation, and migration preview for the legacy `studio.toml` placeholder. Add tests and run format, clippy and tests before moving on. Then work through M2–M7 sequentially, prioritizing the fully offline synthetic-media end-to-end workflow before any live API integration. Use OpenRouter for v0.1, but behind a provider trait; respect approval, privacy, cost, and no-fake-results requirements. Commit work in reviewable increments. At each milestone report what is implemented, how it was verified, and any limitations. Do not introduce a GUI, hosted backend or unrequested changes to *The Hidden City* canon.

**Final delivery checklist:** binary build, useful `--help`, machine-readable CLI, demo scaffolder, legacy migration, reference manifests and approvals, model discovery, OpenRouter mock+live adapter, voice integration, strict budget and recoverable jobs, bounded director agent, local synthetic render, real selected-take render, QA/report provenance, tests, docs, CI and precompiled release automation.
