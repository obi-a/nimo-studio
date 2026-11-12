# Manual live-provider canary

No live requests run in CI. A canary requires a real environment-only API key, original/consented approved references and voices, configured private staging, a currently compatible model with a verified price bound, and an explicit small USD cap.

Start with one short shot, inspect its real downloaded MP4 and usage, then test controlled dialogue and a multi-shot scene. Use runtime-discovered IDs; documentation examples are not permanent model recommendations.

```sh
nimo doctor
nimo models list --kind video --refresh
nimo models show CHOSEN_MODEL
nimo scene preflight SCENE_ID --video-model CHOSEN_MODEL
nimo scene produce SCENE_ID --dry-run --budget-usd EXPLICIT_CAP --video-model CHOSEN_MODEL
# Review references, model/input mode, privacy disclosure, and the exact cap first.
nimo shot generate SHOT_ID --budget-usd EXPLICIT_CAP --video-model CHOSEN_MODEL --max-attempts 1
```

Do not substitute a mock success for this test. Record provider schema, model/endpoint, pricing units, actual reported charges, staging behavior, elapsed time, output hashes, duration/dimensions, and human continuity/voice findings. Keep URLs/keys private. If a SKU or voice capability remains ambiguous, record the blocker rather than approving a guessed estimate.

This canary has **not been run** as part of the implementation. No production references, explicit canary budget, or per-run spending consent were supplied.
