# Server System (`server/`)

The private, self-hosted server that owns organizational commitment memory and forgiving multi-turn SMS sessions.

- `pledge-domain/` — Pure, zero-I/O semantic types (`PhoneNumber`, `CommitmentId`, `ProposalText`, `CommitmentWindow`, `RiskList`, `ClarificationRound`, `LearningTrace`), locked 3-field `Forecast`, and `SessionState` state machine.
- `pledge-store/` — `Store` trait and atomic JSON file commitment ledger (`JsonFileStore`).
- `pledge-server/` — Axum HTTP webhook server (`/health`, `/webhooks/vonage/*`, `/api/v1/forecast`), `AppService`, interactive SMS simulator (`pledge sim`), and continuous-learning trace exporter (`pledge export-traces`).

## SMS iteration profile

Run `just serve-sms-iteration` with the local model endpoint and `TYPESAFE_API_KEY` configured in `.env`. This profile uses the existing SMS ledger at `server/data/ledger.json`. Pass a different ledger path as the recipe argument when starting an isolated session. The ordinary server keeps Jev opt-in through `PLEDGE_SMS_JEV`.

Jev reads the active draft and estimates whether it needs a clearer outcome or date and how much work is involved. Local Qwen3.5-4B reads the draft and recent outcomes for the forecast. The server uses its local calendar and actual roster to offer a working date and a likely owner. If Jev is unavailable, the local model and date rules still work. The final SMS shows the risk and numbered adjustments from the stored forecast.

Try `Email the revised quote to Acme`, then `NEW: Migrate the warehouse to Atlas`. Use `STATUS` to see the threads and `BACK TO Acme` to return to the original offer. A yes to a proposed owner/date gets a forecast. A subsequent yes tracks that forecast. Naming a teammate proposes the owner and leaves their acceptance open.
