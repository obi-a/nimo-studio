# Troubleshooting

- **No project:** use `--project PATH`, or run inside a directory beneath `nimo.toml`.
- **Legacy marker:** preview `nimo project migrate --from studio-0.1`; applying migration creates a backup and preserves prose.
- **Missing FFmpeg:** install FFmpeg and ffprobe separately on PATH, or set `NIMO_FFMPEG` and `NIMO_FFPROBE` to executable paths. Run `nimo doctor`.
- **Missing credentials:** run `nimo auth status` to inspect sources without showing keys. Export the supported variable in your shell, use `--env-file PATH`, or remember a private file with `nimo auth env-file set PATH`. Nimo does not load `.env` automatically. See [credentials and fish setup](credentials.md).
- **Credential file moved or invalid:** select a replacement with `nimo auth env-file set PATH`, or clear the setting with `nimo auth env-file unset`. An explicit `--env-file PATH` overrides the remembered path for one invocation. Existing shell variables win, even when empty; unset an empty variable to use the file value.
- **Missing/unapproved references:** inspect `nimo refs show SCENE_ID`. Import candidates with provenance/rights, then explicitly approve the correct role/version. An exterior shot does not need unrelated character faces.
- **Dialogue blocked:** declare exact speaker IDs and dialogue turns; approve a stable voice, wardrobe, and set. Unknown cloning, voice support, audio format, or pricing cannot be guessed.
- **Input-mode mismatch:** an approved composite first frame can guide models that cannot combine frame and identity inputs. Its use is disclosed; continuity is still uncertain.
- **Unknown model price:** refresh discovery. An unfamiliar SKU is not automatically treated as per-second billing. Choose a verified compatible model or adapt the provider against current official documentation.
- **Missing media after cloning:** copy the selected media separately, or fetch intentionally LFS-tracked bytes; verify SHA-256. Nimo does not invent absent takes.
- **Interrupted generation:** inspect jobs and resume acknowledged IDs. `submission_uncertain` requires provider-side investigation; never clear the ID/ledger to force another purchase.
- **Locked run:** another process owns it. OS locks release when a process exits; do not delete a live lock to run two schedulers.
- **Partial cut:** exit 9 is intentional. Inspect marked slates, missing dialogue, QC warnings, and the run ledger before approving takes.
- **Stale agent proposal:** create a fresh proposal against the current source instead of applying an old patch.

Verbose diagnostics and provider errors must not expose keys, signed URL queries, or raw recordings. Local operational state is ignored by Git. Keep it when investigating interrupted paid work.
