---
type: index
date: 2026-11-28
tags:
  - meta
  - index
ai-first: true
---

# Vault Index

> **For future agents:** Read this catalog first to locate any project, architecture, decision, or board note in the Pledge knowledge base.

## Meta
- [[_CLAUDE]] — Operating rules and folder map for this vault
- [[CRITICAL_FACTS]] — Always-loaded project snapshot
- [[log]] — Pointer to per-day operation logs in `Logs/`

## Projects
- [[Pledge]] — Master project note, goals, live status, and links to decisions

## Architecture
- [[Workspace Overview]] — Rust crate boundaries, strict typing contracts, and test strategy

## Concepts
- [[Distil Training for Laymen]] — Plain-English guide to teacher-student distillation in Distil Labs and what the 226-row local experiment taught us
- [[Evaluation & Honest Comparison]] — Benchmark matrix (Heuristic, Zero-Shot 4B, Distilled 4B, Cloud LLM, Jev, Eevo) and data scaling reality
- [[Jev]] — Decision model benchmark baseline
- [[Eevo]] — Consequence decision model benchmark baseline

## Decisions (ADRs)
- [[ADR-001 — Server-Side Local 4B Model]] — Why the decision model lives on a private local server rather than a phone client or cloud LLM
- [[ADR-002 — SMS as the Single Standard via Vonage]] — Why SMS is the flagship UX behind a transport-agnostic Rust trait
- [[ADR-003 — Strict Semantic Types and Property Testing]] — Why we ban stringly-typed APIs, anonymous intervals, and untyped semantic numbers
- [[ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop]] — 3-turn SMS clarification state machine and closed-loop trace export for local model retraining
- [[ADR-005 — Commitment Evidence and Outcome Learning]] — Proposed separation of promise recognition, clarification and delivery forecasting after iteration one
- [[ADR-006 — Pure-Rust TursoDB Memory and Conversational Voice Layer]] — Pure-Rust TursoDB default store, `SmsComposer` voice layer, multi-topic live drafts, `VonageChannel` sandbox 2-way, and live `GET /api/v1/traces`
- [[ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction]] — Parallel de-identified, 5-feature commitment-only datasets (`train-v2` & `test-v2`) cleaned from existing v1 data
- [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]] — Reversible SFT experiments, the untrained Qwen baseline, and evidence needed to change training methods

- [[ADR-009 — Models and Suggestions in SMS Iterations]] — Jev clarification, local Qwen feasibility and thread-specific owner/date suggestions
- [[ADR-010 — Four-Partner Live Architecture and Expanded D5 Decision Matrix]] — Vonage 2FA gate, Tavily + Gemini 4 + `gemini-decision-1` live SMS routing, offline mode, and 10-model `D5` benchmark
- [[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]] — Normalized v2 TursoDB tables (`session_threads`, `commitment_revisions`, `suggestion_feedback`, `outreach_check_ins`), censored pre-commit/renegotiation learning, morning briefs, and due-soon reminders

## Boards & Daily
- [[Hackathon Board]] — Kanban board for Macathon deliverables
- [[2026-11-28]] — Daily log for workspace bootstrap and hardening
- [[2026-11-29]] — Repaired v2 benchmark review and follow-up experiment
