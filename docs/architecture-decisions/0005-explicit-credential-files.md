# Explicit credential files

Nimo supports shell credentials and an explicitly selected, data-only credential file. This extends the initial environment-only setup while keeping provider adapters environment-based and keeping secrets outside film repositories and ordinary configuration.

- A global `--env-file PATH` selects a file for one invocation. `nimo auth env-file set PATH` validates a file and remembers only its canonical absolute path in user settings; `unset` removes that setting without touching the file. Project configuration cannot select a credential file.
- Never discover `.env` files from the current directory, a project root, or ancestors. Relative explicit paths are relative to the invocation directory; `--project` does not change their meaning.
- Existing environment variables, including empty values, are preserved. An explicit file replaces the remembered file for that invocation. Invalid selected files fail before providers are constructed; file-management commands, help and completions remain usable for recovery.
- Accept only the supported OpenRouter, ElevenLabs and S3 credential variables. Parse bounded UTF-8 assignments as literal data, with no execution or expansion. Reject duplicate, malformed and unrelated assignments without including secret excerpts in errors. File content cannot enable proxy trust, mock mode, privacy changes or spending.
- Prepare all credentials in synchronous startup, then export missing variables before starting Tokio or other threads. Do not mutate the process environment from asynchronous provider code.
- `auth status` and `doctor` expose availability and source metadata only. They never verify a key remotely or claim live integration success. User settings and comments are preserved; no credentials are copied into settings, canon, logs or renders.
- Offline regressions use isolated user settings, dummy credential files and loopback HTTP mocks. All existing privacy, reference, voice, spending and director-approval gates remain in force.
