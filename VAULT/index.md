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

## Boards & Daily
- [[Hackathon Board]] — Kanban board for Macathon deliverables
- [[2026-11-28]] — Daily log for workspace bootstrap and hardening
