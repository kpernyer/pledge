---
type: decision
date: 2026-11-29
status: accepted
tags:
  - decision
  - tursodb
  - schema
  - learning
  - collaboration
ai-first: true
---

# ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs

> **For future agents:** Defines the normalized v2 TursoDB relational schema (`SCHEMA_VERSION = v2_sequence_and_collaboration`), separating personal vs. organisational state, multi-threaded session drafts, Job-1 suggestion feedback, Job-2 censored/observable commitment revisions, and proactive morning briefs & due-soon check-ins.

## Context

Our synthetic training experiments (`61369a9e` on `D5` and `3eaebeec` on `v2-label`) proved two lessons:
1. Synthetic text alone rewards surface shortcuts (e.g., `Duration: -> out_of_scope`), whereas real value comes from **two narrower learning jobs** grounded in actual user interactions:
   - **Job 1 (Make the next conversation easier):** Which suggested owner, date, or risk adjustment did the user accept, override, delegate, or dismiss?
   - **Job 2 (Make the next forecast more trustworthy):** Did the accepted commitment land on scope, time, and quality — **without** flattening pre-commit steering (e.g., Friday flagged risky → moved to Monday → delivered Monday) or post-commit extensions (`EXTEND <ID> <new date>`) into false on-time labels for the original Friday deadline, and **keeping unanswered follow-ups strictly as `Unanswered` / unknown**?
2. Multi-user single-organisation collaboration requires SQL-queryable separation between **personal state** (a user's accountable commitments, `Session` active/parked threads, verification, opt-out) and **organisational state** (shared team commitments, `effective_due_date` indexes for morning briefs and upcoming/overdue check-in reminders).

## Decision

1. **Normalized 8-Table TursoDB Schema ([turso_store.rs](../../../server/pledge-store/src/turso_store.rs)):**
   - `organisations` & `users` (`idx_users_org_verified_active` indexing verified, non-opted-out members).
   - `processed_messages` (Vonage `message_uuid` idempotency).
   - `sessions` & `session_threads` (projects active + parked `ThreadId` drafts, stage, and offered `DraftOffer` into SQL columns for morning briefs and thread auditing).
   - `commitments` (preserves **immutable** `proposal` and `initial_due_date` per `AGENTS.md` §4 alongside `responsible_phone`, `effective_due_date`, `has_fixed_deadline`, `model_version`, `pre_commit_revisions`, and `renegotiation_count`, indexed by `idx_commitments_org_open_due`).
   - `commitment_revisions` (append-only trajectory steps tagged with `RevisionStage` — `DraftEvaluated`, `AcceptedPromise`, `RenegotiatedAfterCommit` — and `OutcomeCensoring` — `SupersededBeforeCommit`, `AbandonedDraft`, `Observable`, `SupersededByRenegotiation`).
   - `suggestion_feedback` (discrete Job-1 ground truth: `SuggestionSubject` × `SuggestionResolution` such as `AcceptedAsOffered`, `DateOverridden`, `SelectedAdjustmentOption`, `OwnerDelegated`, `KeptAsWrittenDespiteRisk`, `DismissedOrCancelled`).
   - `outreach_check_ins` (daily-deduplicated `MorningBrief`, `UpcomingReminder`, and `OverdueNudge` rows defaulting to `CheckInStatus::Unanswered`).
2. **Nuanced Outcome Calibration ([learning.rs](../../../server/pledge-domain/src/learning.rs), [commitment.rs](../../../server/pledge-domain/src/commitment.rs)):**
   - `Open` and `Cancelled` commitments emit `None` from `to_learning_trace()` (unanswered = unknown).
   - Commitments extended post-commit (`renegotiation_count > 0`) and closed with `DONE` emit `delivered_as_promised: false` and `delivered_after_renegotiation: true`, preserving both truths: the original deadline slipped, while the renegotiated promise was kept.
3. **Proactive Agent Workflows ([collaboration.rs](../../../server/pledge-server/src/collaboration.rs), [http.rs](../../../server/pledge-server/src/http.rs)):**
   - `POST /api/v1/orgs/{org_id}/morning-brief` + SMS `BRIEF`: dispatches personalised morning briefs (personal overdue/due-soon + personal parked threads + team due-today).
   - `POST /api/v1/orgs/{org_id}/reminders` + SMS `ON TRACK <ID>` / `EXTEND <ID> <new date>`: nudges accountable owners ahead of due dates while blocking deadline extensions on fixed/immovable cutoffs.
   - `GET /api/v1/learning-dataset`: exports the full `LearningDatasetBundle`.

## Related
- [[Pledge]] · [[ADR-005 — Commitment Evidence and Outcome Learning]] · [[ADR-006 — Pure-Rust TursoDB Memory and Conversational Voice Layer]] · [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]] · [[ADR-009 — Models and Suggestions in SMS Iterations]] · [[index]] · [[2026-11-29]]
