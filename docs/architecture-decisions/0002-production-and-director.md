# Bounded production and director operations

- Production quotes bind creative inputs, approved reference/voice snapshots, models, prices, attempt limits, and cap with a hash. Material changes require a fresh authorization.
- Scene-wide screenplay coverage is checked deterministically. Models cannot approve dropped lines, altered speakers, or rewritten dialogue.
- All paid operations reserve integer USD micros before submission. Unknown charges retain their reservations; an overrun stops further paid work.
- Intent is durable before network I/O and acknowledged video IDs are immediately persisted. Ambiguous paid submissions are not retried; resume polls/downloads existing IDs only.
- An ambiguous video submission consumes its attempt and keeps its full reservation. After persisting this outcome, the scheduler can process independent shots in the same authorized plan. It reports the unresolved shots even when other takes pass. Resume skips missing IDs so it can recover later acknowledged jobs.
- Parallelism bounds active remote video jobs. State writes remain serialized under OS locks. Cancellation stops scheduling but cannot reverse remote purchases.
- The director has typed tools and host-owned permissions, with capped context, model rounds, tool calls, time, and total spending. Its scene production suballocation shares the inference ledger.
- Agents write proposals and source hashes. Applying changes requires explicit director confirmation and preserves history. Canon approvals, unrestricted shell, deletions, and Git pushes are unavailable to the model.
- QC checks local bytes, decode, duration, dimensions, and requested audio. Continuity and performance remain uncertain; lip sync is never claimed verified.
- Provider media is read as MP4 or MP3 with network protocols disabled in FFmpeg. Playlists cannot fetch arbitrary remote content during QC/rendering.
- Live speech pricing, cloning, paid vision QC, and redirect-based downloads remain blocked without verified capability and cost bounds. Mock support is not live-provider certification.
- Explicit `--experimental-native-audio` selects a run-scoped provider-generated voice review, separate from controlled custom voices. It still requires approved visual inputs, exact canonical dialogue assignment, supported audio/timing, privacy policy and capped spend consent. It does not approve or replace custom voice assets and never activates as a fallback. Source voice files and ordinary production gates remain unchanged. All shots may retain native ambience, while only assigned dialogue may be requested; wording, identity and lip sync remain unverified until reviewed.
