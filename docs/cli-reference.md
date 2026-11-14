# CLI reference

Run `nimo --help` and `nimo <command> --help` for complete argument lists. Global `--project`, `--json`, `--quiet`, `--verbose`, and `--yes` are accepted after subcommands as well as at the root.

| Command group | Operations |
| --- | --- |
| `new` | Embedded `empty` or `demo` scaffold, optional Git initialization, read-only dry-run |
| `project` | `validate [--strict]`, `info`, `migrate [--from studio-0.1] [--apply]` |
| `config` | `show --effective`, `set KEY VALUE --scope user|project` |
| `scene` | `list`, `show`, `new`, `plan`, `preflight`, `produce`, `render` |
| `shot` | `list SCENE_ID`, `show SHOT_ID`, `generate SHOT_ID` |
| `character`, `vehicle`, `location` | `list`, `show ID` |
| `refs` | `import`, `list`, `show SCENE_ID`, `validate SCENE_ID`, `approve ASSET_ID --confirm` |
| `voice` | `show`, `set --model ID --voice ID|--reference FILE [--approve] --rights …` |
| `take` | `list SHOT_ID`, `select SHOT_ID TAKE_ID --confirm` |
| `job` | `list`, `show`, `resume`, `cancel --confirm` |
| `costs` | `show [--scene ID]` |
| `agent` | Interactive director or a bounded one-shot instruction; proposal inspection/application |
| `demo` | `render SCENE_ID` using visibly synthetic local FFmpeg clips |
| `doctor`, `status`, `completions` | Environment readiness, project state, shell completion generation |

`--dry-run` performs no writes or paid calls. It uses local catalog caches, reports unknown estimates, and never refreshes models implicitly. Standalone `scene plan` takes `--budget-usd` and `--approve-spend` because planning inference may cost money.

`--dry-run` and `--resume` cannot be combined: the CLI and production service reject the combination with exit 2 before recovery, provider polling, or filesystem writes.

`scene plan --replace-draft` preserves shots with director-approved selections in `production/selected-takes.yaml`, as well as shots already marked approved in frontmatter. New suggestions remain available in the proposed plan files. The result lists `updated_files` and `preserved_shots`; `active_shots_updated` reflects whether an active shot file actually changed.

For noninteractive spending, both a positive explicit `--budget-usd` and `--approve-spend` are required. Interactive runs show a quote and ask for specific capped approval. `--yes` cannot approve money, references, voices, or takes.

Production supports model preferences, attempts, bounded parallelism, optional dialogue skipping, resume, and optional rendering. `--experimental-native-audio` explicitly opts into provider audio; approved actor voice identity and wording are not guaranteed. Controlled TTS is the default. Unsupported model controls or unverifiable pricing stop before submission.

`scene render --output PATH` uses a path relative to the project root and refuses overwrites. `--allow-partial` inserts marked slates and returns 9. `--open` requests the operating system's viewer. Normal CLI commands never open a GUI implicitly.

JSON output follows `schemas/cli-result.schema.json`: `schema`, `ok`, `data`, and `errors`. Diagnostics/progress use stderr. Exit codes: 0 success; 2 usage/configuration/strict validation; 3 missing object; 4 blocked preflight; 5 provider failure; 6 spending gate; 7 director approval gate; 8 media failure; 9 partial review; 10 unexpected internal I/O/error; 130 interruption where applicable.
