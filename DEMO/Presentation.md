---
marp: true
theme: default
size: 16:9
paginate: true
footer: "Pledge · One slice in organisational learning - Less is more"
style: |
  section {
    background: #FAF9F6;
    color: #141923;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Display", "Inter", "Helvetica Neue", sans-serif;
    font-size: 20.5px;
    line-height: 1.42;
    padding: 44px 62px 50px 62px;
    justify-content: flex-start;
  }
  section.cover {
    background: radial-gradient(circle at 85% 18%, rgba(20, 184, 166, 0.16), transparent 45%), #0F172A;
    color: #F8FAFC;
    justify-content: space-between;
    padding: 64px 72px 56px 72px;
  }
  h1 {
    font-size: 37px;
    font-weight: 750;
    letter-spacing: -0.03em;
    color: #0F172A;
    margin: 0 0 12px 0;
    line-height: 1.15;
  }
  section.cover h1 {
    color: #FFFFFF;
    font-size: 52px;
    line-height: 1.14;
    letter-spacing: -0.035em;
    margin: 14px 0 22px 0;
    max-width: 980px;
  }
  section.cover h1 .accent {
    color: #5EEAD4;
  }
  .cover-sub {
    font-size: 23px;
    color: #CBD5E1;
    font-weight: 450;
    max-width: 860px;
    line-height: 1.45;
  }
  .cover-bottom {
    display: flex;
    justify-content: space-between;
    align-items: center;
    border-top: 1px solid #1E293B;
    padding-top: 20px;
    font-size: 15px;
    color: #94A3B8;
    letter-spacing: 0.02em;
  }
  .cover-brand {
    color: #F8FAFC;
    font-weight: 700;
    font-size: 17px;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  h2 {
    font-size: 22px;
    font-weight: 650;
    color: #0F766E;
    margin: 0 0 14px 0;
    letter-spacing: -0.015em;
  }
  h3 {
    font-size: 18.5px;
    font-weight: 700;
    color: #0F172A;
    margin: 0 0 8px 0;
    letter-spacing: -0.01em;
  }
  p, ul, ol {
    margin: 0 0 9px 0;
  }
  ul, ol {
    padding-left: 21px;
  }
  li {
    margin-bottom: 7px;
  }
  code {
    font-family: "SF Mono", "JetBrains Mono", Menlo, monospace;
    font-size: 0.82em;
    background: #EFECE6;
    color: #0F172A;
    padding: 2px 6px;
    border-radius: 5px;
    white-space: nowrap;
  }
  .kicker {
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: #0F766E;
    margin-bottom: 6px;
  }
  section.cover .kicker {
    color: #5EEAD4;
    font-size: 13px;
  }
  .grid-2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 22px;
    margin-top: 8px;
    align-items: stretch;
  }
  .grid-3 {
    display: grid;
    grid-template-columns: 1fr 1fr 1fr;
    gap: 18px;
    margin-top: 10px;
    align-items: stretch;
  }
  .card {
    background: #FFFFFF;
    border: 1px solid #E4E1DA;
    border-top: 3px solid #0F766E;
    border-radius: 10px;
    padding: 16px 20px;
    box-shadow: 0 2px 8px rgba(15, 23, 42, 0.03);
  }
  .card-compact {
    font-size: 17.5px;
    line-height: 1.38;
    padding: 14px 18px;
  }
  .card-compact li {
    margin-bottom: 6px;
  }
  .callout {
    background: #F0FDFA;
    border-left: 4px solid #0F766E;
    border-radius: 6px;
    padding: 11px 16px;
    font-size: 18px;
    color: #134E4A;
    margin-top: 14px;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 17.5px;
    background: #FFFFFF;
    border-radius: 8px;
    overflow: hidden;
    border: 1px solid #E4E1DA;
    margin-top: 6px;
  }
  th {
    background: #F3F1EC;
    color: #0F172A;
    font-weight: 700;
    text-align: left;
    padding: 9px 14px;
    border-bottom: 2px solid #DCD8CE;
  }
  td {
    padding: 9px 14px;
    border-bottom: 1px solid #ECE9E2;
    vertical-align: top;
  }
  tr:last-child td {
    border-bottom: none;
  }
  .sms-mini {
    background: #0F172A;
    color: #F1F5F9;
    border-radius: 9px;
    padding: 10px 12px;
    font-size: 13.8px;
    line-height: 1.34;
    margin: 6px 0 11px 0;
  }
  .sms-row-u {
    background: #0F766E;
    color: #FFFFFF;
    border-radius: 7px 7px 2px 7px;
    padding: 5px 9px;
    margin: 0 0 5px 44px;
  }
  .sms-row-a {
    background: #1E293B;
    border: 1px solid #334155;
    color: #E2E8F0;
    border-radius: 7px 7px 7px 2px;
    padding: 5px 9px;
    margin: 0 24px 5px 0;
  }
  .pill-yes {
    color: #0F766E;
    font-weight: 700;
  }
  .pill-no {
    color: #64748B;
    font-weight: 600;
  }
  footer {
    font-size: 13px;
    color: #64748B;
    left: 62px;
    bottom: 18px;
  }
  section::after {
    font-size: 13px;
    color: #64748B;
    right: 62px;
    bottom: 18px;
  }
---

<!-- _class: cover -->
<!-- _paginate: false -->
<!-- _footer: "" -->

<div>
<div class="kicker">PLEDGE · BIG BERLIN HACK · NOVEMBER 2026</div>

# One slice in organisational learning - <span class="accent">Less is more</span>

<div class="cover-sub">
Thin, just-in-time SMS dialogs prepared by agents, backed by a single-purpose local 4B model and sequence-preserving commitment memory.
</div>
</div>

<div class="cover-bottom">
  <span class="cover-brand">Pledge</span>
  <span>Self-Hosted Rust · Vonage · Distil Labs · Google DeepMind · Tavily · TursoDB</span>
</div>

---

<div class="kicker">01 · THE PROBLEM & WHY IT MATTERS</div>

# Commitments Break in Hallways, Not Dashboards

<div class="grid-2">
<div class="card">

### Why Existing Tools Miss the Moment
- Broken promises rarely start during execution—they start the second someone says *"Sure, Friday works"* on a call or walking out of a meeting.
- **Dashboards are passive and heavy.** Nobody opens Jira or fills out a ticket form mid-conversation.
- **General cloud chatbots are the wrong shape.** Eight-second essays, sycophantic encouragement (*"You've got this!"*), and sensitive team delivery history leaving your perimeter.

</div>
<div class="card">

### Why One Thin Slice Changes Execution
- **Present where promises happen:** Plain **SMS and WhatsApp**—zero install, already in every pocket.
- **Just-in-time, prepared by agents:** Infer the working date, teammate, and top delivery risk so steering takes **one word** (`tomorrow`, `1`, `YES`).
- **Organisational learning from one honest slice:** Instead of scraping noisy chat logs, learn strictly from what was promised, what shifted, and whether it landed.

</div>
</div>

<div class="callout">
<strong>Why it matters:</strong> Catching unrealistic scope or timing in 5 seconds—before a promise is locked—prevents weeks of downstream slip.
</div>

---

<div class="kicker">02 · PARTNER TECHNOLOGIES & TRUST BOUNDARY</div>

# Five Technologies, Five Narrow Roles

Each component handles **one job** inside a strict Rust boundary (`#![forbid(unsafe_code)]`, 75 contract & property tests):

| Layer | Partner / Stack | Single Purpose | Team History Access |
|---|---|---|---|
| **Reach & 2FA** | **Vonage** (Messages v1 + Verify v2) | Zero-install SMS/WhatsApp + 6-digit OTP phone ownership gate | <span class="pill-no">Messages only</span> |
| **Fast Routing** | **Google** `gemini-decision-1` (+ `Jev`) | 200–310 ms, zero-output-token intent & draft-clarity routing | <span class="pill-no">None</span> |
| **Outside Facts** | **Tavily** + **Google** `Gemini 4` | Under-320-char grounded web answers mid-thread without touching drafts | <span class="pill-no">None</span> |
| **Risk Judgment** | **Distil Labs** + Local `Qwen3.5-4B` | Deterministic 3-field feasibility & adjustment forecast (0.0 temp) | <span class="pill-yes">Local server only</span> |
| **Team Memory** | Pure-Rust `TursoDB` | 9 normalized SQL tables for threads, promises, revisions & check-ins | <span class="pill-yes">Owns local DB</span> |

<div class="callout">
<strong>Offline guarantee:</strong> Set <code>PLEDGE_OFFLINE=true</code> and the entire commitment loop runs locally on <code>Qwen3.5-4B</code> + <code>TursoDB</code> with zero internet.
</div>

---

<div class="kicker">03 · OUR WORK — SMS DIALOG FLOW & COMMITMENT LEARNING</div>

# Thin SMS Dialogs & Sequence-Preserving Learning

<div class="grid-2">
<div class="card card-compact">

### 1. The Just-In-Time SMS Dialog
<div class="sms-mini">
  <div class="sms-row-u">Kenneth: Send supplier security contract to IKEA</div>
  <div class="sms-row-a">Pledge: Put you down for Mon Nov 30? Say yes, change date, or name Hans.</div>
  <div class="sms-row-u" style="margin-bottom:0;">Kenneth: Hans by Friday → <em>Pledge notifies Hans's phone to accept/adjust</em></div>
</div>

- **Agent-prepared defaults:** Working dates, org roster handoffs, and 1-word steering (`tomorrow`, `1`, `YES`)—never locking an unaccepted task.
- **Multi-threaded & time-aware:** Up to 5 parked threads (`NEW:`, `BACK TO`), side-effect-free Tavily detours, and *In regards to "..."* anchoring.
- **Proactive nudges:** Short **Morning Briefs** and due-soon check-ins (`ON TRACK`, `EXTEND`, `DONE`) only when action is needed.

</div>
<div class="card card-compact">

### 2. Specialized 4B Model & `TursoDB` Learning
- **Single-purpose `Qwen3.5-4B`:** Rust enforces verbal acceptance and fixed cutoffs; the local 4B model scores conditional `high | medium | low` risk + ≤3 adjustments (**81.6%** in-scope on 189-row D5, **0/30** false-optimism errors, **$0** local).
- **Job 1 — Faster dialogs (`suggestion_feedback`):** Records exact agent offer vs. discrete user choice (`AcceptedAsOffered`, `DateOverridden`, `OwnerDelegated`).
- **Job 2 — Censored outcomes (`commitment_revisions`):**
  - Pre-commit steering (Friday → Monday) marks Friday `SupersededBeforeCommit`.
  - Post-commit `EXTEND` keeps the original promise immutable (`delivered_as_promised: false`, `delivered_after_renegotiation: true`).
  - Unanswered open items remain strictly `Unanswered`.

</div>
</div>

---

<div class="kicker">04 · FINAL REFLECTION</div>

# What "Less Is More" Taught Us

<div class="grid-3">
<div class="card">

### 1. Narrow Roles Beat Monolithic Prompts
Across 10 models on D5, zero-token decision models (200–310 ms) excelled at clarity gating (85–97%), local `Qwen3.5-4B` excelled at private risk bands + advice, and Rust types guaranteed invariants neither model should guess.

</div>
<div class="card">

### 2. Benchmarks Catch Synthetic Shortcuts
On 184 v2-label briefs, full-depth 32-block cloud SFT ($0.06) jumped **0/22 → 22/22** on bare effort estimates—by memorizing `"Duration:"` → ask a question, rejecting 22/30 valid dated plans. Removable LoRA + frozen gates kept us honest.

</div>
<div class="card">

### 3. Prepare the Choice; Keep Ownership Human
An agent shouldn't be another dashboard demanding upkeep, nor can a synthetic teacher know if Monday's quote actually shipped. Agents belong in the thin moment before you give your word—preparing clear facts while accountability stays human.

</div>
</div>

<div class="callout" style="margin-top: 22px;">
<strong>One slice, done right:</strong> Agent-prepared SMS choices · Single-purpose local <code>Qwen3.5-4B</code> · Honest organisational learning in <code>TursoDB</code>.
</div>
