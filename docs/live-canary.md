# Manual live-provider canary

No live requests run in CI. A canary requires a real environment-only API key, original/consented approved references, a documented input delivery route, a currently compatible model with a verified price bound, and an explicit small USD cap. Dialogue tests additionally require approved voices and a supported speech route or approved exact recorded performances. Local inline image delivery is implemented for compatible video requests and mock-tested against the documented OpenRouter contract; S3 is optional. A paid run must still establish real input consumption and output behavior; see the [compatibility note](providers.md#video-catalog-compatibility--checked-2026-11-24).

Start with one short silent shot using `--skip-dialogue`, inspect its real downloaded MP4 and usage, then test controlled dialogue and a multi-shot scene. A silent test leaves the dialogue scene incomplete. Acceptance of the new local-file delivery route must include a real run without S3 credentials. Use runtime-discovered IDs; documentation examples are not permanent model recommendations.

```sh
nimo doctor
nimo models list --kind video --refresh
nimo models show CHOSEN_MODEL --kind video --refresh
nimo shot generate SHOT_ID --dry-run --skip-dialogue --budget-usd EXPLICIT_CAP --video-model CHOSEN_MODEL --max-attempts 1
# Review references, model/input mode, privacy disclosure, and the exact cap first.
nimo shot generate SHOT_ID --skip-dialogue --budget-usd EXPLICIT_CAP --video-model CHOSEN_MODEL --max-attempts 1
```

Do not substitute a mock success for this test. Record provider schema, model/endpoint, pricing units, actual reported charges, staging behavior, elapsed time, output hashes, duration/dimensions, and human continuity/voice findings. Keep URLs/keys private. If a SKU or voice capability remains ambiguous, record the blocker rather than approving a guessed estimate.

## First manual run — 2026-11-24

One separately authorized Wan 3.0 attempt, capped at USD 1.20, accepted two approved inline image references and downloaded a real 1920×1080 H.264 MP4, approximately six seconds at 30 fps. OpenRouter reported USD 0.72; Nimo reconciled that amount with no unresolved reservation. No S3 delivery or automated-test credential was used.

Technical transport and aggregate reported billing passed for that run. Creative acceptance failed: the video included cockpit cuts and takeoff rather than one parked-aircraft exterior. It also returned a non-silent AAC track despite `generate_audio=false`. Inspection found that the prompt included the entire scene's action/camera sequence. The original output and production records are preserved; the separate film's canary JSON records the job identity, hashes, probe results and findings.

Shot prompts now exclude unrelated scene actions and dialogue, specify one continuous shot and list only the shot's cast/location. New review renders exclude embedded provider audio when the take explicitly disabled native audio; explicitly requested experimental native audio and legacy takes retain their existing treatment. The provider's audio switch itself is not certified by this workaround. A replacement purchase needs fresh capped consent; this run does not establish a complete scene, dialogue fidelity, or director approval.

Credential setup and read-only model discovery do not authorize purchases. Every live run still requires an explicit cap and spending consent.

The director subsequently accepted provider-generated voices for an exploratory whole-scene review and deferred custom voices. That direction is implemented through explicit native-audio mode, retaining native voices/ambience while preserving canonical dialogue requests and visual approvals. It is separate from controlled custom-voice acceptance. The proposed full-scene purchase is ten fresh shots totaling 74 seconds, one attempt each, under a separately confirmed cap.
