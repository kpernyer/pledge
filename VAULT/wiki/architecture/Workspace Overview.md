---
type: architecture-overview
date: 2026-11-29
tags:
  - architecture
  - rust
  - tursodb
ai-first: true
---

# Workspace Overview

> **For future agents:** Current map of Pledge's five Rust crates, trait boundaries, 9-table `TursoDB` schema, and verification suite (`74` tests).

## Subsystems & Crate Contracts

| Subsystem | Path | Responsibility | Core Traits / Types |
|---|---|---|---|
| **Interaction** | `interaction/pledge-transport` | Outbound SMS/WhatsApp delivery, Vonage Verify v2 / OTP 2FA, HS256 JWT + SHA-256 `payload_hash` webhook verification, terminal simulator | `Transport`, `TwoFactorVerifier`, `VonageMessagesClient`, `VonageVerifyV2Client` |
| **Server (Domain)** | `server/pledge-domain` | Validated semantic newtypes, default-closed `AcceptanceEvidence`, locked 3-field `Forecast` + fixed-deadline guardrail, `DraftOffer`, `ThreadRecency`, `Session`, two-job learning types | `PhoneNumber`, `CommitmentId`, `CommitmentWindow`, `CommitmentRecord`, `CommitmentRevision`, `SuggestionFeedbackRecord`, `OutreachCheckIn` |
| **Server (Store)** | `server/pledge-store` | Embedded pure-Rust `TursoDB` (`v2_sequence_and_collaboration`, 9 tables) and in-memory/JSON `JsonFileStore` | `Store`, `TursoStore`, `JsonFileStore` |
| **Server (Runtime)** | `server/pledge-server` | Multi-threaded `AppService`, Morning Briefs & due-soon reminders, post-commit `EXTEND` renegotiation, Axum webhooks/APIs, CLI (`sim`, `serve`, `org`, `monitor`, `export-traces`) | `AppService`, `http::router` |
| **Model (Inference)** | `model/inference` | OpenAI-compatible local `Qwen3.5-4B` client, `SmsComposer`, optional `JevClient` & `GeminiDecisionClient`, `TavilyClient` + `LiveWorldKnowledgeClient`, offline mock | `ModelClient`, `SmsComposer`, `WorldKnowledgeClient` |
| **Model (Eval & Training)** | `model/eval`, `model/training`, `model/data/*` | Frozen `D5` (`189` rows) & `v2` / `v2-label` (`184` rows) benchmarks, MLX & Distil Cloud LoRA scripts and artifacts | `EVALUATION.md`, `run_benchmark.py`, `scope.md`, `scope-v2.md` |

## `TursoDB` Relational Layout (`server/data/pledge.db`)

1. `organisations` — Single-org team metadata (`org_id`, `name`, `created_at`).
2. `users` — Phone-identified members (`user_id`, `org_id`, `phone`, `display_name`, `verified_at`, `opted_out`).
3. `processed_messages` — Webhook `message_uuid` idempotency table.
4. `sessions` — Canonical per-phone `Session` JSON snapshot.
5. `session_threads` — Normalized active + parked draft threads (`thread_id`, `phone`, `topic_label`, `is_active`, `stage`, `offered_kind`, `offered_date`, `revision_count`).
6. `commitments` — Shared ledger with immutable `proposal` & `initial_due_date` plus `effective_due_date`, `responsible_phone`, `has_fixed_deadline`, `model_version`, `pre_commit_revisions`, and `renegotiation_count`.
7. `commitment_revisions` — Sequence-preserving Job-2 trajectory (`DraftEvaluated`, `AcceptedPromise`, `RenegotiatedAfterCommit`) with `OutcomeCensoring`.
8. `suggestion_feedback` — Structured Job-1 offer/adjustment resolution records.
9. `outreach_check_ins` — Daily-deduplicated `MorningBrief`, `UpcomingReminder`, and `OverdueNudge` tracking.

## Related
- [[Pledge]]
- [[ADR-003 — Strict Semantic Types and Property Testing]]
- [[ADR-010 — Four-Partner Live Architecture and Expanded D5 Decision Matrix]]
- [[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]]
