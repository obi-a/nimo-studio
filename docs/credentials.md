# Credentials

Nimo accepts provider credentials from your shell environment or an explicitly selected credential file. It never searches the current directory, the film project, or parent directories for `.env` files. Setup and inspection work outside a project and make no network requests.

## Use a credential file

Keep the file outside your film repository, for example `~/.config/nimo/credentials.env`. Create the directory if needed and edit the file locally:

```sh
mkdir -p ~/.config/nimo
```

The file uses `NAME=value` entries. Replace the placeholder with your key:

```dotenv
OPENROUTER_API_KEY=replace-with-your-key
```

Limit access to your account on Unix, then remember the file:

```sh
chmod 600 ~/.config/nimo/credentials.env
nimo auth env-file set ~/.config/nimo/credentials.env
nimo auth status
```

These commands also work in fish. Nimo validates the file and stores only its canonical absolute path as `credentials.env_file` in its **user** `config.toml`. `NIMO_CONFIG_HOME` can select an alternative user settings directory. Existing user settings and comments are preserved. No key is copied into settings, film metadata, or the shell configuration. Later invocations read the file again, including after its keys change, from any working directory.

For one invocation, select a file without remembering it:

```sh
nimo --env-file ~/.config/nimo/credentials.env doctor
nimo --project /path/to/hidden-city --env-file /path/to/other-credentials.env auth status
```

`--env-file` is a global flag and also works after subcommands. Relative file paths are resolved from the current working directory, independently of `--project`. A remembered path is absolute, so moving between project subdirectories does not change which file is read.

Forget the remembered path with:

```sh
nimo auth env-file unset
```

This leaves the credential file intact. You can replace or unset a remembered path even if the old file has moved, become unreadable, or contains invalid data. Help, version output, and shell completions also remain available. Other commands report a configuration error for an unreadable or invalid selected file; they do not silently select another source. An explicit `--env-file` can override a broken remembered path.

## Use shell variables

In fish:

```fish
set -gx OPENROUTER_API_KEY 'your-openrouter-api-key'
nimo auth status
```

In Bash or Zsh:

```sh
export OPENROUTER_API_KEY='your-openrouter-api-key'
nimo auth status
```

Nimo inherits these variables when launched from the same shell. Shell credential managers, CI environment injection, and direnv continue to work. A `.env` file alone is not loaded automatically; direnv may load one into the shell if you explicitly configure and authorize it.

## Precedence and inspection

1. Existing process environment variables win. Even an explicitly empty shell variable is preserved; unset it to allow the file's value to apply.
2. `--env-file PATH` selects the file for this invocation.
3. Otherwise Nimo uses the file remembered by `nimo auth env-file set PATH`, if any.

The explicit and remembered files are alternatives, not merged layers. Empty file values are treated as unconfigured. Parsing must succeed for the entire selected file before any values are made available to providers. File values are exported within Nimo before its async runtime starts; the parent shell is unchanged.

`nimo auth status --json` reports `env_file`, `env_file_source` (`flag`, `user`, or `unset`), and each supported variable's `configured` flag and `source` (`environment`, `env-file`, or `unset`). `nimo doctor` includes the same credential report. Neither prints keys or contacts a provider. Presence does not verify that a key is valid, that an account has funds, or that live generation works.

## Supported file contents

Credential files accept only:

- `OPENROUTER_API_KEY`
- `ELEVENLABS_API_KEY`
- `NIMO_S3_ACCESS_KEY_ID`
- `NIMO_S3_SECRET_ACCESS_KEY`
- `NIMO_S3_SESSION_TOKEN`

Use UTF-8 text of at most 64 KiB, with one assignment per line. Blank lines, `#` comment lines, CRLF line endings, a leading UTF-8 BOM, optional `export`, and single- or double-quoted values are supported. Unquoted values may have comments preceded by whitespace. Double quotes support escaped quotation marks and backslashes. Multiline values, control characters, duplicate names, unsupported variables, and malformed assignments are rejected with a line number and no secret excerpt.

Values are literal data. Nimo does not execute shell commands or expand `$VARIABLE`, `${VARIABLE}`, backticks, or `$(commands)`. A general-purpose `.env` containing other settings must be split into a credential-only file. Provider origins, proxy trust, mock mode, privacy controls, pricing evidence, and spending settings cannot be supplied by a credential file; keep those in their existing explicit configuration or shell environment.

Credentials never authorize a purchase or asset approval. Reference, voice, privacy, spending, and director-approval requirements apply to every credential source. Automated tests use isolated settings, dummy files and keys, and loopback providers; do not point tests at a real credential file.
