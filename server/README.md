# Server Subsystem (`server/`)

Self-hosted Rust domain logic, normalized `TursoDB` persistence, multi-threaded SMS session handling, and proactive organisation workflows.

## Crates

### 1. `pledge-domain` — Pure Semantic Types & State Machines (Zero I/O)
- **Validated primitives (`primitives.rs`, `org.rs`):** `PhoneNumber` (E.164), `CommitmentId` (`C-...`), `OrgId` (`ORG-...`), `UserId` (`USR-...`), `ProposalText`, `OutcomeNote`, `SmsBody`, `ModelPrompt`, `EndpointUrl`, `ModelName`, `ProviderMessageId`, `OtpCode` (constant-time comparison), `VerificationWindow`, `OtpAttemptBudget`, `HistoryLimit` (`1..=5`), `RequestTimeout`, `SamplingTemperature`, `ClarificationRound` (`1..=3`), `AdjustmentChoice` (`1..=3`), `SearchQuery` (`1..=400`).
- **Acceptance & Fixed-Deadline Guardrails (`acceptance.rs`, `forecast.rs`):**
  - `AcceptanceEvidence::evaluate`: Default-closed undertaking check rejecting bare assignments, unanswered questions, silent nods, acknowledgements (*"Yes, I received the request"*), tentative replies (*"I'll try"*), and negations (*"has not accepted"*).
  - `Forecast::enforce_fixed_deadline_constraints`: Locks the 3-field schema (`success_likelihood`, `primary_risks` `<= 3`, `recommended_adjustments`) and strips date-moving suggestions whenever the proposal carries a rigid/regulatory/portal cutoff.
- **Draft Suggestions & Due-Date Extraction (`suggestion.rs`, `dialog.rs`):**
  - `WorkSize` & `DraftOffer` (`SelfAndDate`, `Date`, `SelfOwner`), including closed-grammar single-turn date overrides (`DraftOffer::apply_date_override`) and deterministic `extract_due_date` (ignoring unanchored effort phrases like `"Duration: 3 weeks"` or `"will take 3 days"`).
  - `ThreadRecency`: Concise replies within `90s`; explicit `"In regards to \"<subject>\" — ..."` anchoring after pauses.
- **Two-Job Learning & Outreach Contracts (`learning.rs`, `commitment.rs`, `session.rs`):**
  - `ThreadId`, `RevisionId`, `FeedbackId`, `CheckInId`, `RevisionIndex` (`0..=100`), `LookaheadHorizon` (`1..=14` days).
  - `RevisionStage` (`DraftEvaluated`, `AcceptedPromise`, `RenegotiatedAfterCommit`) and `OutcomeCensoring` (`SupersededBeforeCommit`, `AbandonedDraft`, `Observable`, `SupersededByRenegotiation`).
  - `SuggestionSubject` × `SuggestionResolution` for structured Job-1 conversation feedback.
  - `CommitmentRecord` (immutable `proposal` & `initial_due_date`, mutable `effective_due_date` & `renegotiation_count`) and `LearningTrace` (`delivered_as_promised` vs. `delivered_after_renegotiation`).

### 2. `pledge-store` — Normalized `TursoDB` & In-Memory Store
- **`TursoStore` (`turso_store.rs`):** Pure-Rust embedded SQLite-compatible engine (`turso`, `SCHEMA_VERSION = v2_sequence_and_collaboration`) with 9 indexed tables:
  1. `organisations`
  2. `users` (`idx_users_org_verified_active`)
  3. `processed_messages` (Vonage `message_uuid` idempotency)
  4. `sessions`
  5. `session_threads` (SQL projection of active + parked draft threads per user)
  6. `commitments` (`idx_commitments_org_open_due`, `idx_commitments_owner_closed_created`, `idx_commitments_responsible_closed_created`)
  7. `commitment_revisions` (`idx_revisions_commitment`, `idx_revisions_thread`)
  8. `suggestion_feedback` (`idx_suggestion_feedback_org_time`)
  9. `outreach_check_ins` (`UNIQUE(recipient_phone, kind, local_date, commitment_key)`)
- **`JsonFileStore` (`lib.rs`):** Full `Store`-trait parity for `.json` ledger paths and fast in-memory tests.

### 3. `pledge-server` — Axum HTTP API, Proactive Outreach & CLI
- **SMS Commands:** `YES`/`KEEP`, `1`–`3`/`ADJUST`, `NO`/`CANCEL`, `NEW: <task>`, `BACK TO <topic>`, `STATUS`, `BRIEF`, `ON TRACK <ID>`, `EXTEND <ID> <new date / note>`, `DONE <ID>`, `LATE <ID> [note]`, `MISSED <ID> [note]`, `CREATE <Org> | <Name>`, `JOIN <ORG-ID> <Name>`, `VERIFY <6-digit OTP>`, `STOP`/`START`, plus open-world questions (`AskWorld`).
- **HTTP Endpoints (`http.rs`):**
  - `GET /health`
  - `POST /webhooks/vonage/inbound`, `POST /webhooks/vonage/status`
  - `POST /api/v1/forecast` (requires confirmed owner acceptance), `POST /api/v1/draft-feasibility`
  - `GET /api/v1/traces`, `GET /api/v1/learning-dataset`
  - `POST /api/v1/orgs`, `POST|GET /api/v1/orgs/{org_id}/users`, `GET /api/v1/orgs/{org_id}/view`
  - `POST /api/v1/orgs/{org_id}/2fa/start`, `POST /api/v1/orgs/{org_id}/2fa/verify`
  - `POST /api/v1/orgs/{org_id}/morning-brief`, `POST /api/v1/orgs/{org_id}/reminders`
  - `POST /api/v1/chat`, `GET /api/v1/monitor`

## Optional Jev Draft-Clarity Profile

Run `just serve-sms-iteration` (or pass `--sms-jev` / `PLEDGE_SMS_JEV=true` with `TYPESAFE_API_KEY` set) to send only the active SMS draft text to `Jev` for ambiguity and `WorkSize` detection while keeping the organisation roster, parked threads, `TursoDB` commitment history, and `Qwen3.5-4B` feasibility forecasting local. If `Jev` is disabled or unreachable, deterministic domain rules and local `Qwen3.5-4B` run standalone.
