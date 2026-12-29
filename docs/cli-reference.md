# CLI reference

Run `nimo --help` and `nimo <command> --help` for complete argument lists. Global `--project`, `--env-file PATH`, `--json`, `--quiet`, `--verbose`, and `--yes` are accepted after subcommands as well as at the root.

| Command group | Operations |
| --- | --- |
| `new` | Embedded `empty` or `demo` scaffold, optional Git initialization, read-only dry-run |
| `project` | `validate [--strict]`, `info`, `migrate [--from studio-0.1] [--apply]` |
| `config` | `show --effective`, `set KEY VALUE --scope user|project` |
| `auth` | [`status`, `env-file set PATH`, `env-file unset`](credentials.md); local credential-source inspection and a user-scoped remembered path |
| `media` | [`inspect SOURCE`, `frames`, `contact-sheet`, `waveform`, `audio`; sound `import` and director `approve`](editorial.md) |
| `edit` | [`init SCENE_ID`, `show PLAN`, `validate PLAN`, `render PLAN`, `versions SCENE_ID`, `compare SCENE_ID --from N --to N`](editorial.md) |
| `film` | [`validate PLAN`, `render PLAN`](editorial.md) for ordered immutable scene edits |
| `scene` | `list`, `show`, `new`, `plan`, `preflight`, `produce`, `render`, [`spatial SCENE_ID [--shot SHOT_ID] [--check]`](project-format-v0.1.md#spatial-continuity) |
| `shot` | `list SCENE_ID`, `show SHOT_ID`, `generate SHOT_ID` |
| `character`, `vehicle`, `location` | `list`, `show ID` |
| `refs` | `import`, `generate`, `pending`, `inspect ASSET_ID`, `runs`, `recover RUN_ID`, `list`, `show SCENE_ID`, `validate SCENE_ID`, `approve ASSET_ID --confirm` |
| `voice` | [`generate`, `audition`, `runs`, `recover`](voices.md), `import CHARACTER_ID [FILE]`, `list [CHARACTER_ID]`, `pending`, `inspect ASSET_ID`, `approve ASSET_ID --confirm`, `show`, legacy `set` |
| `performance` | [`generate`, `preview`, `approve-scene`](voices.md), `import SHOT_ID FILE --turn N`, `list [SHOT_ID] [--pending]`, `inspect ASSET_ID`, `approve ASSET_ID --confirm` |
| `models` | `list --kind MODALITY [--refresh]`, cached `show MODEL_ID`, endpoint-bound `show MODEL_ID --kind MODALITY --refresh` |
| `take` | `list SHOT_ID`, `review SHOT_ID TAKE_ID [findings] --confirm`, `reviews SHOT_ID TAKE_ID`, `select SHOT_ID TAKE_ID --confirm` |
| `job` | `list`, `show`, `resume`, `cancel --confirm` |
| `costs` | `show [--scene ID]` |
| `agent` | Interactive director or a bounded one-shot instruction; proposal inspection/application |
| `demo` | `render SCENE_ID` using visibly synthetic local FFmpeg clips |
| `doctor`, `status`, `completions` | Environment readiness, project state, shell completion generation |

`--dry-run` performs no writes or paid calls. It uses local catalog caches, reports unknown estimates, and never refreshes models implicitly. Standalone `scene plan` takes `--budget-usd` and `--approve-spend` because planning inference may cost money.

`--env-file PATH` selects a credential-only file for one invocation; otherwise the remembered user path is used. Existing environment variables win. Nimo never searches for `.env` files automatically. Relative explicit paths use the invocation directory, including with `--project`. `auth status` and `doctor` report availability and sources without keys or network requests. Credential setup never grants spending or asset approval. See [credentials](credentials.md) for supported variables, file syntax, and recovery.

`scene produce --experimental-native-audio` explicitly selects provider-generated voices and ambience for an exploratory review. It defers custom voice setup while preserving approved visuals, canonical dialogue, privacy and spending gates. It does not approve custom voice assets. Native wording and identity require listening review; audio is retained on all shots, with no dialogue requested on silent-dialogue shots. This option conflicts with `--skip-dialogue`. Default production continues to require approved custom voices or recorded performances.

For a single audio-guided close-up, preview the cost and data transfers with

```sh
nimo shot generate SHOT_ID --experimental-performance-reference tmp0.cc \
  --video-model alibaba/wan-3.0 --max-attempts 1 --dry-run
```

This experimental mode requires one approved, original fictional Voice Design
performance and approved still references. A live run requires separate consent
to the spending cap and temporary hosting. It sends the scripted MP3 to
[tmp0.cc](https://tmp0.cc/) with a one-hour expiry, checks the downloaded bytes
against the approved digest and supplies a short-lived [HTTPS audio reference](https://openrouter.ai/docs/api_reference/videos#reference-urls)
to OpenRouter and Alibaba. The host and link holders can read the recording.
If the host explicitly reports that scanning is disabled, Nimo records a warning.
It requires a locally decoded MP3, matching file identity and download limits,
low risk, no conflicting file type or isolation flags, and a byte-for-byte match
on download. Failed, unknown, or unfinished scans block submission.
Nimo requests early deletion when the attempt ends. An interrupted process
may leave the upload until expiry. A signed URL and deletion token stay in memory.

The resulting candidate retains the model's own soundtrack. The existing take
selection and scene render are unchanged. Check the line, actor identity, pacing
and lip sync before selecting it. A model can reinterpret an audio reference.

`--dry-run` and `--resume` cannot be combined: the CLI and production service reject the combination with exit 2 before recovery, provider polling, or filesystem writes.

If the provider may have accepted a video but returned no usable job ID, production holds the full reservation, skips further attempts at that shot and continues independent shots within the approved quote. It processes acknowledged jobs in the batch and can render a partial review when usable takes are available. The run reports `SUBMISSION_UNCERTAIN` with exit 5 and JSON fields `uncertain_shots`, `completed_shots` and `review_path` in the error context. A definite rejection, cancellation, spending violation or other blocking error still stops scheduling.

Resume checks all acknowledged video jobs, even those listed after an unresolved submission. It never purchases unsent shots or repeats an uncertain request. A provider may still be processing an unacknowledged request. Check provider activity and review the remaining cap before explicitly authorizing a replacement. Starting a new scene run can purchase provisional shots again.

`scene plan --replace-draft` preserves shots with director-approved selections in `production/selected-takes.yaml`, as well as shots already marked approved in frontmatter. New suggestions remain available in the proposed plan files. The result lists `updated_files` and `preserved_shots`; `active_shots_updated` reflects whether an active shot file actually changed.

For noninteractive spending, both a positive explicit `--budget-usd` and `--approve-spend` are required. Interactive runs show a quote and ask for specific capped approval. `--yes` cannot approve money, references, voices, or takes.

Production supports model preferences, attempts, bounded parallelism, optional dialogue skipping, resume, and optional rendering. `--experimental-native-audio` explicitly opts into provider audio; approved actor voice identity and wording are not guaranteed. Controlled TTS is the default. Unsupported model controls or unverifiable pricing stop before submission.

`--generation-duration SECONDS` explicitly purchases a supported duration at least as long as the source shot. Controlled/silent footage is trimmed from its tail to the source duration. Native dialogue trimming remains blocked. Approved exact recorded performances replace synthesis for their canonical turns; no default or prompted voice is substituted. See the [local workflow](local-production.md) for import, storage and candidate generation examples.

`scene render --output PATH` uses a path relative to the project root and refuses overwrites. `--allow-partial` inserts marked slates and returns 9. `--open` requests the operating system's viewer. Normal CLI commands never open a GUI implicitly.

JSON output follows `schemas/cli-result.schema.json`: `schema`, `ok`, `data`, and `errors`. Diagnostics/progress use stderr. Exit codes: 0 success; 2 usage/configuration/strict validation; 3 missing object; 4 blocked preflight; 5 provider failure; 6 spending gate; 7 director approval gate; 8 media failure; 9 partial review; 10 unexpected internal I/O/error; 130 interruption where applicable.
