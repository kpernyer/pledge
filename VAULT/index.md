---
type: index
date: 2026-11-29
tags:
  - meta
  - index
ai-first: true
---

# Vault Index

> **For future agents:** Read this catalog first to locate current architecture, concept, and decision notes in the Pledge knowledge base. Full chronological engineering history, discussions, and trade-offs are consolidated in [`../HISTORY.md`](../HISTORY.md).

## Meta & History
- [[_CLAUDE]] — Operating rules and folder map for this vault
- [[CRITICAL_FACTS]] — Always-loaded snapshot of the current system state
- [`../HISTORY.md`](../HISTORY.md) — Unified engineering history, iterations, discussions, and trade-offs
- [[log]] — Pointer to per-day operation logs in `Logs/`

## Projects & Architecture
- [[Pledge]] — Current system overview, capabilities, and links to architecture & decisions
- [[Workspace Overview]] — Five-crate Rust boundaries, 9-table `TursoDB` schema, and trait contracts

## Concepts & Benchmarks
- [[Evaluation & Honest Comparison]] — Frozen `D5` (`189` rows) and `v2` / `v2-label` (`184` rows) benchmark results and lessons learned
- [[Distil Training for Laymen]] — Plain-English explanation of teacher-student SFT, MLX/Distil LoRA, and what synthetic shortcuts taught us
- [[Jev]] — TypeSafe AI zero-output-token decision model contract (`jev-1.14.0`)
- [[Eevo]] — Eevo SystemOne and Consequence decision model contracts (`eevo-1.4`)

## Decisions (ADRs)
- [[ADR-001 — Server-Side Local 4B Model]] — Running the 4B forecaster on a self-hosted server rather than a mobile client or cloud-only API
- [[ADR-002 — SMS as the Single Standard via Vonage]] — Messaging-first UX behind a channel-agnostic `Transport` trait
- [[ADR-003 — Strict Semantic Types and Property Testing]] — Domain newtypes, bounded intervals/quantities, and mandatory negative + `proptest` suites
- [[ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop]] — 3-turn SMS clarification state machine and closed-loop trace export
- [[ADR-005 — Commitment Evidence and Outcome Learning]] — *(Superseded by ADR-007 & ADR-011)* Initial design separating acceptance evidence from outcome learning
- [[ADR-006 — Pure-Rust TursoDB Memory and Conversational Voice Layer]] — Embedded `TursoDB`, `SmsComposer` separation, multi-topic drafts, orgs/users, and Vonage webhook security
- [[ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction]] — Server-side `AcceptanceEvidence` gate and repaired `v2` (`184`-row) feasibility benchmark
- [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]] — Controlled MLX & Distil Cloud LoRA evaluation and why unadapted `Qwen3.5-4B` remains the active checkpoint
- [[ADR-009 — Models and Suggestions in SMS Iterations]] — Optional `Jev` clarity check, local `Qwen3.5-4B` forecasting, and single-turn `DraftOffer` date overrides
- [[ADR-010 — Four-Partner Live Architecture and Expanded D5 Decision Matrix]] — Vonage 2FA gate, side-effect-free `Tavily` + `Gemini` open-world routing, offline mode, and 10-model `D5` results
- [[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]] — Normalized 9-table `TursoDB` v2 schema, censored sequence learning, Morning Briefs, and due-soon reminders

## Boards & Operation Logs
- [[Hackathon Board]] — Deliverable status board
- [[2026-11-28]] — Daily note (`2026-11-28`)
- [[Logs/2026-11-28|2026-11-28 Log]] · [[Logs/2026-11-29|2026-11-29 Log]] — Append-only operation logs
