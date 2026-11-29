---
type: decision
date: 2026-11-28
status: superseded
tags: [decision, forecasting, continuous-learning]
ai-first: true
---

# ADR-005 — Commitment Evidence and Outcome Learning

> **For future agents:** Historical design note superseded and implemented in concrete form by [[ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction]] (`AcceptanceEvidence` server gate) and [[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]] (censored `commitment_revisions` + `suggestion_feedback`). See [`../../../HISTORY.md`](../../../HISTORY.md) for the full timeline.

## Why change the system

Today the SMS service looks up recent outcomes by sender and asks one model call to recognize a promise, assess risk and draft advice. Both the base model and the first adapter missed all 59 pilot cases reclassified as needing clarification under the stricter definition. In Ravi’s case the adapter forecast high and asked him to confirm in the same answer. A valid JSON parser alone would accept that contradiction. The first batch contained 150 paired scenarios in which the owner's response changed. A planning record that simply lists an owner gives a different kind of evidence. [Run and benchmark](../../../model/training/iteration-1/local-eval/results.md)

## Proposed design

1. **Capture the evidence.** At the inference boundary, use the local base model to extract the speaker, the accountable owner, the undertaking, the observable result and the latest timing others may rely on. Attach the supporting message and words to each extracted fact. Track an earlier target separately. A first-person promise, a clear report that the owner agreed, and an owner-confirmed reply in the conversation can establish acceptance. A requester listing a name, a hope, silence or an unexplained nod leaves it unresolved. Keep the sender and owner distinct.
2. **Make the routing decision in the server.** Return a typed clarification if owner acceptance, deliverable or dependable timing is missing. Use one short question to resolve the gap, retaining facts already established. A direct “yes” binds to the specific proposal and the speaker who replied. Pass a confirmed commitment to the risk scorer only when its required evidence is present. Use this policy for both SMS and the forecast API. A separately requested what-if assessment can use a draft and its assumptions without recording a promise or creating a delivery label.
3. **Forecast from the situation.** Start with the base risk assessor on recognized commitments. Give it the original deliverable, quality and timing, plus available evidence about comparable past outcomes, schedule slack and deadline rigidity, dependencies and capacity relative to the work. Record unknowns explicitly. A lack of history is distinct from a history of missed promises. Budget, staffing and titles are optional inputs when they establish a relevant fact, such as funding awaiting approval. Keep the identity mapping in the local ledger for attribution and history retrieval. Pass role aliases and decision-time history summaries downstream. Substitute aliases consistently so that requester, owner, team and vendor remain distinguishable.
4. **Render the existing contract.** Rust builds the three-field forecast from the route and validates it. The clarification route can only render `out_of_scope` and a question about the missing evidence. The forecast route supplies a band and up to three grounded risks. Generate adjustments from supported actions, with a fixed-date constraint excluding any action that moves the date. Serialization can guarantee structure. Evidence interpretation and advice quality still need behavioral tests.
5. **Learn from follow-through.** Save a decision-time snapshot of the promise, context, prediction, model version and any later adjustment as a separate event. For the delivery target, compare observed delivery against the original scope, time and agreed quality. Keep open, unknown and cancelled cases distinguishable and track how many have usable outcomes. The existing trace export includes free-text proposals and prior predictions. Derive a local feature-and-outcome export from the snapshots, keeping predictions for comparison and observed outcomes for supervision. Verify that history belongs to the accountable owner before using it. Outcome traces alone cannot label ambiguous requests that never became promises. Maintain a separately reviewed set for recognition.

## Compute and evidence

Local inference, outcome storage, MLX training and local scoring can run independently of Distil. Distil supplied synthetic generation and validation for iteration one and remains an optional source of synthetic cases or compute. The M2 Max completed the final-block adapter after an eight-block attempt exhausted GPU memory. A 32-block QLoRA run and its runtime remain unmeasured on this machine. Real SMS already traverses the messaging provider. Local training keeps its input on the Mac, and raw proposal text can still contain names even when the export omits phone numbers.

## First experiment

- Run the current single call and the proposed evidence extraction plus routing on the same fresh, independently labeled scenarios using base Qwen. Keep model weights and inputs fixed. Include bare assignments, reported agreements, first-person promises, vague dates, target-versus-promise dates, and third-party senders. Hold out whole scenario families and vary names with the expected answer fixed. Treat D5 as a regression benchmark after using it to diagnose failures.
- Count premature forecasts and unnecessary clarification requests separately. Inspect whether each question resolves the actual missing fact. On accepted commitments, compare band accuracy, valid output and advice that violates fixed constraints. Prefer the proposed route only if it reduces premature forecasts without an unacceptable increase in needless questions or degraded forecasts.
- As closed commitments accumulate, compare a local historical success-rate baseline with a simple model using the proposed context features. Use later commitments for evaluation, only history available at prediction time, and check observed success rates by band. Test each optional feature group with and without it. Consider additional LoRA training only after identifying a specific residual error and a held-out measure of improvement.

## Related

[[Pledge]] · [[ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop]] · [[index]] · [[2026-11-28]]
