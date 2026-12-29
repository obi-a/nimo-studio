# Headless voice casting and dialogue

Use the director agent or the CLI from a film project. The same services, local audio files and approval records support both. The ElevenLabs adapter has offline HTTP and media tests. Account access, billing, voice quality and lip sync still need live verification.

## Setup

Install FFmpeg and ffprobe and supply `ELEVENLABS_API_KEY` in the environment or an explicitly selected [credential file](credentials.md). Direct voice commands use ElevenLabs alone. The director also needs the configured OpenRouter text model and key. Run `nimo doctor` to check local tools and credential sources, or `nimo auth status` for credentials alone. Both make no network requests.

The adapter uses the [Voice Design API](https://elevenlabs.io/docs/api-reference/text-to-voice/design) with `eleven_ttv_v4`, [save voice](https://elevenlabs.io/docs/api-reference/text-to-voice/create), and [speech generation](https://elevenlabs.io/docs/api-reference/text-to-speech/convert) with `eleven_v4`. Use a key with access to these operations and read access to the [subscription](https://elevenlabs.io/docs/api-reference/user/subscription/get), [models](https://elevenlabs.io/docs/api-reference/models/list) and chosen voices. Do not store credentials in a film. Nimo sends the approved voice ID and directed text for a reading, or the description and sample passage for a design. Saving sends the selected preview ID, asset name and description. No recordings are uploaded for cloning. The adapter blocks a provider exclusion for ElevenLabs, required zero retention or a data collection denial because it cannot verify those restrictions across all these operations.

### Cost limits

Check the [account terms and current API rates](https://elevenlabs.io/pricing/api). [Voice Design](https://elevenlabs.io/docs/eleven-creative/voices/voice-design) charges for the preview text once per batch. Saving a selected voice uses a custom voice slot and a voice operation. Check the specific account's conversion from design credits to USD. Do not assume that the speech rate applies to design.

Set `NIMO_ELEVENLABS_PRICING` in the operator environment to a JSON object with reviewed upper bounds for the applicable account. Replace each placeholder below with actual evidence. Omit an operation's rate if unavailable. Nimo will block that operation.

```json
{
  "tier": "ACCOUNT_TIER",
  "valid_until": "RFC3339_EXPIRATION",
  "source": "NONSECRET_RATE_REVIEW_REFERENCE",
  "design_usd_per_character": "DECIMAL_USD_CEILING",
  "speech_usd_per_character": "DECIMAL_USD_CEILING"
}
```

Use a short expiry and a nonsecret review identifier. The quote records this information. Rates are decimal strings in dollars per character, including applicable multipliers and fees. Nimo checks the account tier before submitting. The operator verifies the ceilings. The provider does not supply an advance USD quote here. As of 2026-12-17 Nimo rejects speech ceilings below the published Eleven v4 list rate of USD 0.08 per 1,000 characters. It conservatively counts UTF-8 bytes, includes inserted tags and every requested variant, and rounds each request up to whole USD micros. Dry runs require the reviewed rates and defer network checks. Real generation requires an explicit cap and consent. Use `--approve-spend` only for an authorized noninteractive run. Never rely on `--yes` for approval.

## Cast an original character

Replace uppercase arguments with project IDs and approved limits. For an agent-driven session, grant one casting batch for a named character per turn.

```sh
nimo agent "Read the profile for CHARACTER_ID. Design an original warm voice with dry humor. Produce an audition reel." --allow-voice CHARACTER_ID --budget-usd CAP
```

The direct workflow also supports `--json`. Use an original 20–1000 character description. Supply a 100–1000 character `--passage` to audition a particular emotional transition or use the default passage. Audition passages remain separate from screenplay dialogue.

```sh
nimo voice generate CHARACTER_ID --prompt 'An adult with a warm tenor, understated humor and easy conversational pacing.' --dry-run
nimo voice generate CHARACTER_ID --prompt 'An adult with a warm tenor, understated humor and easy conversational pacing.' --budget-usd CAP
nimo voice pending
nimo voice audition CHARACTER_ID
nimo voice inspect ASSET_ID
nimo voice approve ASSET_ID --confirm
```

Listen to the WAV in `media/auditions`. The accompanying JSON lists the candidates in sequence with start times and a one-second gap. Repeat `--select ASSET_ID` to narrow the audition. For another batch, revise the description and generate again. Each design batch creates local, versioned candidate MP3s. Only approve a candidate after checking its identity and rights. Approval saves that exact preview in the provider library, verifies its permanent ID, and selects it for the character. Previously selected voices are retained. Imported recordings and existing voice assignments remain supported. An existing designed ID can also be imported with `--provider elevenlabs --model eleven_v4 --voice VOICE_ID` and appropriate rights.

After the director rejects an audition, setting its unapproved candidate record to `status: deprecated` removes it from the active library, pending queue and listening reels. Its ID and version remain reserved, and `nimo voice inspect ASSET_ID` still shows its history. Deleting a recording alone leaves the decision pending and produces a validation warning. An existing approval always takes precedence over candidate status.

## Direct and audition the dialogue

```sh
nimo agent "Propose natural delivery, pauses and offsets for all lines in SCENE_ID." --budget-usd CAP
nimo agent --session SESSION_ID --apply-proposal PROPOSAL_ID
nimo agent --session SESSION_ID --apply-proposal PROPOSAL_ID --confirm
nimo agent "Generate readings for SCENE_ID and assemble a provisional scene preview." --allow-performance SCENE_ID --budget-usd CAP
```

Alternatively edit the optional `performances.json` beside the scene's Markdown. The proposal replaces the complete direction list after confirmation and preserves the prior file. Each entry uses a shot ID and a one-based turn within that shot. Omitted directions use a natural speed of 1.0 with no extra tags.

```json
[
  {
    "shot": "SC001-SH002",
    "turn": 1,
    "direction": {
      "emotion": "thoughtful",
      "delivery": "quiet and intimate",
      "speed": 0.95,
      "pause_after_words": [3],
      "offset_seconds": 0.4,
      "target_seconds": 2.5
    }
  }
]
```

Use short [delivery cues](https://elevenlabs.io/docs/overview/capabilities/text-to-speech/best-practices) and a speed from 0.7 to 1.2. Each pause follows the given one-based word number, counted by whitespace. Tags affect the provider request only. Literal square brackets in screenplay lines are ambiguous and block generation. The start offset must agree with any existing shot offset. Unspecified starts follow the previous performance. The target helps compare actual durations during review. Nimo never stretches a recording to hit it.

```sh
nimo performance generate SCENE_ID --variants 3 --dry-run
nimo performance generate SCENE_ID --variants 3 --budget-usd CAP
nimo performance list SHOT_ID --pending
nimo performance preview SCENE_ID --variant 1
nimo performance generate SCENE_ID --shot SHOT_ID --turn 1 --variants 2 --budget-usd CAP
nimo performance preview SCENE_ID --variant 1 --select PERFORMANCE_ID
nimo performance approve-scene SCENE_ID --preview PREVIEW_ID --confirm
```

Generation requests 1–10 readings per turn, defaulting to three. Without a variant, the preview uses the newest candidate or recording per turn. A variant selects the newest matching generated reading. Repeat `--select` for individual overrides. Check the entire WAV for exact words, identity, pacing and emotional delivery. Preview timing uses the planned shots, including silent reactions. It does not follow arbitrary edits of an older review cut. Any overlap or overflow requires a different reading or a reviewed timing change.

Scene approval binds the preview WAV, ordered performances, script, directions and voice assignments. A single immutable approval file records the complete selection. Individual `performance approve` remains available. Regular `scene produce` reuses approved audio at no further speech cost and still requires its own visual approvals and budget. Explicit native-audio review remains separate. Lip sync requires independent verification.

## Recover and audit

Use `nimo voice runs --json` and `nimo costs show`. Character usage is recorded separately from USD. Unknown dollar charges retain the full reservation. `nimo voice recover RUN_ID` registers already received audio without requesting replacement generations. A lost submission receipt requires checking provider activity before a fresh authorization. An uncertain save blocks repeat creation. If the remote voice exists, verify its identity and import its permanent ID for director approval. If a preview expires, audition a newly authorized batch. No voice is automatically deleted or replaced.

Retain local state for unfinished registration and keep run, approval and media records backed up. Quotes and candidate records include private creative text. Fixture runs and recordings carry fixture provenance and cannot establish production identity.
