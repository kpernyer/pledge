# Server System (`server/`)

The private, self-hosted server that owns organizational commitment memory and forgiving multi-turn SMS sessions.

- `pledge-domain/` — Pure, zero-I/O semantic types (`PhoneNumber`, `CommitmentId`, `ProposalText`, `CommitmentWindow`, `RiskList`, `ClarificationRound`, `LearningTrace`), locked 3-field `Forecast`, and `SessionState` state machine.
- `pledge-store/` — `Store` trait and atomic JSON file commitment ledger (`JsonFileStore`).
- `pledge-server/` — Axum HTTP webhook server (`/health`, `/webhooks/vonage/*`, `/api/v1/forecast`), `AppService`, interactive SMS simulator (`pledge sim`), and continuous-learning trace exporter (`pledge export-traces`).
