# Bounded production and director operations

- Production quotes bind creative inputs, approved reference/voice snapshots, models, prices, attempt limits, and cap with a hash. Material changes require a fresh authorization.
- Scene-wide screenplay coverage is checked deterministically. Models cannot approve dropped lines, altered speakers, or rewritten dialogue.
- All paid operations reserve integer USD micros before submission. Unknown charges retain their reservations; an overrun stops further paid work.
- Intent is durable before network I/O and acknowledged video IDs are immediately persisted. Ambiguous paid submissions are not retried; resume polls/downloads existing IDs only.
- Parallelism bounds active remote video jobs. State writes remain serialized under OS locks. Cancellation stops scheduling but cannot reverse remote purchases.
- The director has typed tools and host-owned permissions, with capped context, model rounds, tool calls, time, and total spending. Its scene production suballocation shares the inference ledger.
- Agents write proposals and source hashes. Applying changes requires explicit director confirmation and preserves history. Canon approvals, unrestricted shell, deletions, and Git pushes are unavailable to the model.
- QC checks local bytes, decode, duration, dimensions, and requested audio. Continuity and performance remain uncertain; lip sync is never claimed verified.
- Provider media is read as MP4 or MP3 with network protocols disabled in FFmpeg. Playlists cannot fetch arbitrary remote content during QC/rendering.
- Live speech pricing, cloning, paid vision QC, and redirect-based downloads remain blocked without verified capability and cost bounds. Mock support is not live-provider certification.
