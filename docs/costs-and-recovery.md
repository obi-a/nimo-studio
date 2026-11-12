# Costs and recovery

USD values use integer micros and decimal JSON strings. Quotes include video, controlled dialogue, planning, retries, and any supported paid operations. Text planning and agent inference reserve conservative endpoint price bounds, including request fees. Unknown billing units block unattended spending.

Each operation records its maximum, reservation, submission state, and provider-reported actual when available. Unknown charges keep their reservation. Reconciliation that exceeds its maximum stops further paid work immediately; local software cannot reverse a charge accepted by a remote provider.

For a scene without shots, one authorized envelope covers a bounded planning phase followed by production. Planning cost or its held reservation is deducted before allocating the remainder. The generated plan is validated and quoted again; inadequate funds or new approval dependencies stop media work while retaining the planning report.

Every paid submission records intent before network I/O. Acknowledged video job IDs are saved immediately. Polling/download retries reuse those IDs. An unacknowledged request becomes `submission_uncertain`; it is never automatically resubmitted. `job resume` polls/downloads existing jobs and cannot recover an unsupported provider lookup by inventing an ID.

```sh
nimo job list --json
nimo job show JOB_ID --json
nimo job resume JOB_ID --json
nimo costs show --json
```

Cancellation stops local scheduling/polling. An active worker observes a cancellation request; the provider may still complete and bill. Reservations remain held. Resume is an intentional request to continue recovery. A completed run is returned without another paid request or another render.

Active state is local under `.nimo/state`; sanitized ledgers and remote IDs are also retained in each scene's `production/runs` so lost local state can be reconstructed. Keep those manifests. Media bytes still need separate backup or selected Git LFS tracking. Never remove a job ID to force a retry.

Private object storage has its own account and billing. Its upload/storage/retrieval fees are separate from OpenRouter inference accounting and must be considered when configuring staging. No automatic credit top-up, cloud provisioning, or live canary runs are scheduled.
