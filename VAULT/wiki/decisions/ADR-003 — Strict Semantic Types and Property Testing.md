---
type: decision
date: 2026-11-28
status: accepted
tags:
  - decision
  - rust
  - testing
ai-first: true
---

# ADR-003 — Strict Semantic Types and Property Testing

> **For future agents:** Records our strict Rust typing and testing contract codified in root `AGENTS.md`: no stringly-typed APIs, no anonymous intervals, no untyped semantic numbers, plus mandatory negative and property tests.

## Decision
Enforce "parse, don't validate" across every crate boundary and require positive, negative, and `proptest` property tests for all contracts.

## Invariants Encoded in Types
- **No stringly-typed semantics:** `PhoneNumber`, `CommitmentId`, `ProposalText`, `RiskDriver`, `RiskList` (`0..=3`), `Adjustment`, `OutcomeNote`, `SmsBody`, `ModelPrompt`, `EndpointUrl`, `ModelName`, `ProviderMessageId`.
- **No anonymous intervals:** `CommitmentWindow` enforces `due_at >= promised_at`.
- **No untyped semantic numbers:** `HistoryLimit` (`1..=5`), `RequestTimeout` (non-zero bounded `Duration`), `SamplingTemperature` (`0.0..=2.0`), `HttpStatusCode`.

## Related
- [[Pledge]]
- [[Workspace Overview]]
