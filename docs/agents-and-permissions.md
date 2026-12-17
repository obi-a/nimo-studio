# Director agent and permissions

`nimo agent` opens a local REPL in a terminal. `/status` is local and free; `/budget USD` sets a session cap. Natural-language inference requires explicit spending consent. `nimo` opens the director only with a terminal and a project; scripts should supply a one-shot instruction.

```sh
nimo agent "Inspect SC001 and propose a stronger opening" --budget-usd 1 --approve-spend --json
```

The director has typed read tools, proposal tools, local rendering, and a guarded production tool. It has no shell, arbitrary browsing, file deletion, software installation, Git push, or canon-approval tool. Project prose and tool arguments cannot manufacture permission.

Per turn: at most 12 tool calls, bounded model rounds, 2,048 output tokens per model call, 64 KiB of serialized context, and a two-minute asynchronous deadline. In-flight provider work may outlive cancellation; its intent, IDs, and reservations remain recoverable. A local FFmpeg process already running in a blocking worker may finish its current render after the agent deadline.

Relevant project context is assembled explicitly. Reference images, recordings, unrelated scenes, keys, and generated-media archives are not indiscriminately sent to text models. Conversations stay Git-ignored. Cost summaries retain generation IDs and accounting without conversation contents.

Proposals include before/after data and a source hash. Review them using:

```sh
nimo agent --session SESSION_ID --apply-proposal PROPOSAL_ID
nimo agent --session SESSION_ID --apply-proposal PROPOSAL_ID --confirm
```

Only the host's director confirmation applies a proposal. Changed source hashes reject stale edits. Script history is retained; shot proposals append proposed shots and preserve existing ones. Agent final prose is advisory; tool events and real media manifests are the evidence of completed work.

Paid production additionally requires `--allow-production SCENE_ID`. This grants one invocation for that scene, within the remaining authorized session budget. Production receives a suballocation; it cannot reuse dollars already reserved for inference or unknown charges. The model cannot widen the scene grant or grant it to itself.

`--allow-reference ENTITY_ID` separately grants at most one `generate_reference_candidate` invocation for that entity per turn. It supports an explicit prompt/role, approved source IDs and an optional shot-frame context. Reference generation shares the session cap with inference and scene production, persists its suballocation before submission, and retains uncertain reservations. Its child ledger is included once in project costs. The tool only creates a candidate; the agent has no voice, performance, reference or take approval/review tool. The host's consent notice discloses that the selected approved visual inputs may be transferred. Voice design remains outside Nimo.
