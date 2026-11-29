---
type: project
date: 2026-11-29
status: active
tags:
  - project
  - rust
  - tursodb
  - local-llm
ai-first: true
timeline:
  - fact: "Bootstrapped 5-crate Rust 2024 workspace and Obsidian knowledge base"
    from: 2026-11-28
    until: present
    learned: 2026-11-28
    source: "[[2026-11-28]]"
  - fact: "Upgraded to 9-table normalized TursoDB v2 schema, Vonage 2FA, proactive org briefs/reminders, and sequence-preserving two-job learning"
    from: 2026-11-29
    until: present
    learned: 2026-11-29
    source: "[[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]]"
---

# Pledge

> **For future agents:** Master overview of Pledge's current production state: a self-hosted Rust commitment system over SMS/WhatsApp (`Vonage` + 2FA) backed by 9-table pure-Rust `TursoDB`, local `Qwen3.5-4B` feasibility forecasting, proactive Morning Briefs and check-in reminders, and sequence-preserving two-job learning. For chronological evolution and trade-offs, see [`../../../HISTORY.md`](../../../HISTORY.md).

## Current Capabilities

1. **Multi-User, Single-Organisation Collaboration:** Verified team members (`Organisation` + `User` gated by Vonage 2FA) share commitment history, teammate owner suggestions, and due-date visibility while keeping personal multi-threaded draft sessions (`sessions` + `session_threads`, up to 5 parked topics per user) isolated.
2. **Low-Friction Conversational Intake:** Calendar- and roster-aware `DraftOffer`s propose self-ownership and working dates, accept single-word date overrides (`"tomorrow"`, `"Thursday"`), anchor returning replies after `>=90s` (`In regards to "<subject>"`), and handle open-world factual questions (`Tavily` + `Gemini 4` / local Qwen) without touching active drafts.
3. **Deterministic Guardrails + Private Local 4B Forecasting:** `AcceptanceEvidence::evaluate` blocks unconfirmed assignments/requests upstream; local `Qwen3.5-4B` produces locked 3-field `Forecast` JSON over private `TursoDB` history (`PLEDGE_OFFLINE=true` runs 100% offline); `Forecast::enforce_fixed_deadline_constraints` strips date-moving advice on fixed cutoffs.
4. **Proactive Outreach & Renegotiation:** Dispatches daily personalised Morning Briefs (`BRIEF`, `POST /api/v1/orgs/{id}/morning-brief`) and due-soon/overdue check-ins (`POST /api/v1/orgs/{id}/reminders`), supporting `ON TRACK <ID>`, `EXTEND <ID> <new date>`, and `DONE` / `LATE` / `MISSED`.
5. **Two-Job Sequence Learning (`GET /api/v1/learning-dataset`):** Captures structured `suggestion_feedback` (Job 1) and append-only `commitment_revisions` with explicit statistical censoring (`SupersededBeforeCommit`, `AbandonedDraft`, `SupersededByRenegotiation`, `Observable`) alongside immutable original promises (Job 2).

## Architecture & Decisions
- [[Workspace Overview]]
- [[Evaluation & Honest Comparison]] · [[Distil Training for Laymen]]
- [[ADR-001 — Server-Side Local 4B Model]] · [[ADR-002 — SMS as the Single Standard via Vonage]] · [[ADR-003 — Strict Semantic Types and Property Testing]] · [[ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop]] · [[ADR-006 — Pure-Rust TursoDB Memory and Conversational Voice Layer]] · [[ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction]] · [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]] · [[ADR-009 — Models and Suggestions in SMS Iterations]] · [[ADR-010 — Four-Partner Live Architecture and Expanded D5 Decision Matrix]] · [[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]]
- Walkthrough & stack deep-dives: [`DEMO/README.md`](../../../DEMO/README.md), [`DEMO/CHALLENGES.md`](../../../DEMO/CHALLENGES.md), [`DEMO/NO_UI_SIDEKICK.md`](../../../DEMO/NO_UI_SIDEKICK.md)
