# AGENTS.md — Engineering & Architecture Standards for Pledge

This file defines the mandatory engineering rules for all human and AI contributors working in this repository. Every change must satisfy these rules before it is considered complete.

---

## 1. Knowledge Base First (`VAULT/`)

This repository includes an Obsidian knowledge base at `VAULT/` (uppercase so it sorts first in directory listings).

- Before making architectural changes, read `VAULT/CRITICAL_FACTS.md` and `VAULT/index.md`.
- After making an architectural decision, adding a crate/API, or finishing a milestone:
  - Record decisions in `VAULT/wiki/decisions/`
  - Update `VAULT/index.md` if any note was added
  - Append a timestamped entry to `VAULT/Logs/YYYY-MM-DD.md`
- Follow `VAULT/_CLAUDE.md` for frontmatter, `[[wikilinks]]`, and AI-first note rules.

## 1.5 Systems Within the System

Keep responsibilities strictly separated across the three top-level subsystems:
- `interaction/` — Messaging transports (`pledge-transport`: Vonage SMS, stdout sim, future Telegram/Signal)
- `server/` — Domain types (`pledge-domain`), ledger (`pledge-store`), HTTP webhooks & CLI (`pledge-server`)
- `model/` — Local inference (`model/inference`), Distil training (`model/training`), datasets (`model/data/train`, `model/data/test`), and evaluation (`model/eval`)

---

## 2. Strict Idiomatic Rust Standards

### 2.1 Parse, Don't Validate — Never Carry Semantics in Strings
- **Forbidden:** Passing raw `String` or `&str` across crate or service boundaries for domain concepts (phone numbers, commitment IDs, proposals, risk drivers, adjustments, SMS bodies, notes, model names, endpoint URLs, prompts, provider message IDs).
- **Required:** Parse untrusted input **once** at the system boundary (HTTP handler, CLI, deserialization) into validated newtypes or enums:
  - `PhoneNumber`, `CommitmentId`, `ProposalText`, `RiskDriver`, `RiskList`, `Adjustment`, `OutcomeNote`, `SmsBody`, `ModelPrompt`, `EndpointUrl`, `ModelName`, `ProviderMessageId`.
- If a domain invariant can be encoded in the type system (e.g., `RiskList` holding at most `3` items, `NonEmpty` text, `OutOfScope` requiring non-empty risks and adjustments), **encode it in the type** so invalid states are unrepresentable.

### 2.2 No Anonymous Intervals
- **Forbidden:** Representing time ranges, deadlines, or numeric intervals as anonymous tuples `(DateTime<Utc>, DateTime<Utc>)`, `(u64, u64)`, or unrelated sibling fields without an invariant check.
- **Required:** Define named, validated interval types (e.g., `CommitmentWindow::new(promised_at, due_at)` enforcing `due_at >= promised_at`) with explicit accessors and domain methods.

### 2.3 No Untyped Numbers Carrying Semantic Meaning
- **Forbidden:** Bare `usize`, `u64`, `i64`, `u16`, or `f32` in public APIs when the number represents a domain quantity (timeouts, history limits, retry counts, sampling temperatures, risk counts, HTTP status codes).
- **Required:** Wrap semantic numbers in domain types with enforced bounds and units:
  - `RequestTimeout` (wrapping `std::time::Duration`, non-zero bounded)
  - `HistoryLimit` (`1..=5`, matching `model/training/scope.md`)
  - `SamplingTemperature` (`0.0..=2.0`, with `SamplingTemperature::DETERMINISTIC`)
  - `HttpStatusCode` (wrapping `u16` for upstream/provider errors)

### 2.4 Explicit Contracts & Error Handling
- Every crate boundary exposes a focused trait (`ModelClient`, `Transport`, `Store`) with explicit input/output types and a dedicated `thiserror::Error` enum.
- `#![forbid(unsafe_code)]` is enforced workspace-wide.
- **No `.unwrap()` or `.expect()`** in non-test library or binary code. Return typed `Result<T, E>`.
- Prefer `std::mem::replace`, borrowing, and zero-allocation formatting (`std::fmt::Write`) over unnecessary clones or intermediate `String` allocations.
- All code must pass:
  ```bash
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```

---

## 3. Mandatory Testing Pyramid

Every public contract and API endpoint must have three layers of tests:

1. **Positive Contract Tests**
   - Valid inputs succeed, preserve invariants, and produce expected domain transitions and HTTP responses.
2. **Negative Tests (Mandatory for Every Boundary)**
   - Reject malformed phone numbers, empty/whitespace-only proposals, oversized risk lists (>3), unknown JSON fields (such as forbidden `decision` keys), incomplete `out_of_scope` forecasts, inverted `CommitmentWindow` intervals (`due_at < promised_at`), out-of-range `HistoryLimit` / `SamplingTemperature` / `RequestTimeout`, missing commitment IDs (`StoreError::NotFound`), invalid HTTP payloads (`400 Bad Request` / `422 Unprocessable Entity`), and upstream model failures (`500`).
3. **Property-Based Tests (`proptest`)**
   - Prove invariants hold across arbitrary generated inputs:
     - `PhoneNumber::parse` normalization & digit-length invariants
     - `CommitmentId::from_raw` idempotence and `C-` prefix guarantee
     - `Forecast` JSON round-trip and schema invariant preservation (`risks.len() <= 3`, `out_of_scope` completeness)
     - `CommitmentWindow` ordering invariant (`due_at >= promised_at`)
     - `Command::parse` totality (never panics on any UTF-8 string)
     - `AppService` session state machine never panics or corrupts state across arbitrary SMS command sequences

---

## 4. Model & Schema Discipline

- The decision model contract (`model/training/scope.md`) is locked to **exact 3-field JSON**:
  - `success_likelihood`: `"high" | "medium" | "low" | "out_of_scope"`
  - `primary_risks`: `0..=3` grounded risk drivers
  - `recommended_adjustments`: concrete, constraint-respecting adjustments
- Planning judgment (`approve` / `adjust_first` / `decline`) must **never** be added to `Forecast`.
- Always preserve the original commitment promise when recording outcomes (`CommitmentRecord.proposal_text` is immutable after creation).
