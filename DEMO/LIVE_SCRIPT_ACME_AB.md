# Full Live Demo Runbook — `Acme AB` (`Kenneth` + `Hans` on WhatsApp)

Every step below has been verified end-to-end by automated integration test (`acme_ab_kenneth_to_hans_handoff_adjust_world_query_and_brief_rehearsal` in [`contracts_and_properties.rs`](../server/pledge-server/tests/contracts_and_properties.rs)).

---

## Step 0 — Start Clean From `0` (Vonage Clearance + Server Restart)

### 0.1 Vonage Dashboard Sandbox Clearance (Both Phones!)
In the **Vonage Developer Dashboard → Messages API Sandbox → WhatsApp**:
1. Confirm the Sandbox number is **`+1 415 738 6102`** (`VONAGE_FROM_NUMBER=14157386102`).
2. **Allowlist BOTH phones** (Sandbox drops outbound messages to any number that hasn't joined!):
   - From **Kenneth's WhatsApp** (`PLEDGE_DEMO_PHONE_1`, `+46706460992`): send the `Join <two words>` phrase shown on the Vonage Sandbox page to `+1 415 738 6102`.
   - From **Hans's WhatsApp** (`PLEDGE_DEMO_PHONE_2`, `+46732346000`): send the exact same `Join <two words>` phrase to `+1 415 738 6102`.
3. Confirm Sandbox Webhooks point to your tunnel forwarding to port **`3001`**:
   - **Inbound:** `https://<your-tunnel-host>/webhooks/vonage/inbound`
   - **Status:** `https://<your-tunnel-host>/webhooks/vonage/status`

### 0.2 Verify `.env` & Restart Server From Clean `0`
Make sure your local `Qwen3.5-4B` server (`127.0.0.1:8080`) is running, then in **Terminal 1**:

```bash
# 1. Stop any old pledge server process from earlier
pkill -f "pledge.*serve" || true

# 2. Wipe TursoDB so we start completely fresh from 0
just reset-db

# 3. Build & start the latest server on port 3001 (matches PLEDGE_SERVER_URL)
just serve
```

In **Terminal 2** (keep visible on screen for the audience — live message & webhook monitor!):
```bash
just monitor
```

---

## Act 1 — Create `Acme AB` & Lock It Down With Vonage 2FA

In **Terminal 3**, load `.env` and create **`Acme AB`**:

```bash
set -a; source .env; set +a

# 1. Create Acme AB — copy the returned ORG-XXXX code (e.g. ORG-A1B2)
just org-create "Acme AB"
export ORG_ID=ORG-XXXX   # <-- paste the printed ORG-... ID here!
```

Now enroll **Kenneth** and enroll **Hans** using **Vonage 2FA** (`Trigger → WhatsApp OTP Delivery → Verification → Access Granted`):

```bash
# 2. Enroll Kenneth
just org-join "$ORG_ID" "$PLEDGE_DEMO_PHONE_1" "Kenneth"

# 3. Trigger Vonage 2FA for Hans — Hans's WhatsApp immediately receives a 6-digit OTP!
just org-join-2fa "$ORG_ID" "$PLEDGE_DEMO_PHONE_2" "Hans"
# -> Enter the 6-digit code that just arrived on Hans's WhatsApp!
#    (Or press Ctrl-C at the prompt and have Hans simply reply `123456` directly in WhatsApp!)
```

*(Optional: replace Terminal 3 with `just org-watch "$ORG_ID"` for a live auto-refreshing `Acme AB` team board!)*

---

## Act 2 — Kenneth Starts a Commitment & Hands Ownership to Hans

Now switch to **Kenneth's WhatsApp** (`+46706460992`):

1. **Kenneth texts a rough hallway promise (missing owner & date):**
   > `Send supplier security contract to customer IKEA`
   - **Pledge replies to Kenneth:** Recognizes `IKEA`, checks the weekday calendar, offers a concrete date, and automatically suggests teammate **Hans** from `Acme AB`:
     *"Can I put you down to do this by Mon Nov 30? Say yes or change the date. Or name someone else, like Hans."*

2. **Kenneth assigns it to Hans with a target date:**
   > `Hans by Friday`
   - **What Pledge does automatically:**
     - Runs local **`Qwen3.5-4B`** feasibility check.
     - **Refuses to let Kenneth unilaterally lock a promise on Hans's behalf** (*owner acceptance gate*), replying to Kenneth:
       *"Draft feasibility (if accepted): MEDIUM — not yet a commitment… (Sent to Hans on their phone to review, adjust, or reply YES to accept.)"*
     - **Simultaneously sends a proactive WhatsApp handoff to Hans's phone (`+46732346000`)** with the draft, likelihood, risk, and numbered adjustment options!

---

## Act 3 — Hans Gets Notified, Asks a Curveball Question, Adjusts & Locks

Now hold up **Hans's WhatsApp** (`+46732346000`), which just buzzed with:
> *Heads up from Kenneth (Acme AB) — proposed for you:*
> *"Send supplier security contract to customer IKEA. by Friday"*
> *Looks doable, with some risk…*
> *1) …*
> *Choose a number, text a change, or YES to track as written.*

1. **Hans asks a random curveball question BEFORE answering (Tavily + Gemini 4 + `gemini-decision-1`):**
   > `Find information about IKEA`
   *(or `What is the capital of Botswana?`)*
   - **Pledge replies to Hans:** Answers the open-world lookup concisely **without corrupting Hans's pending commitment**, and adds:
     *(In regards to "Send supplier security contract to customer IKEA" — your commitment draft is still saved; reply anytime to continue it.)*

2. **Hans adjusts or adds detail to the commitment:**
   - Either tap the model's suggested adjustment:
     > `1`
   - Or text Hans's own refinement:
     > `Include legal sign-off and send initial draft by Thursday`
   - **Pledge replies to Hans:** Merges Hans's adjustment, re-runs local **`Qwen3.5-4B`**, and shows the updated forecast!

3. **Hans accepts & locks ownership:**
   > `YES`
   - **Pledge replies to Hans:**
     *"Tracked as C-XXXX (MEDIUM). When it wraps up, text DONE C-XXXX, LATE C-XXXX, or MISSED C-XXXX."*

---

## Act 4 — Proactive Sidekick Agent Briefs, Multi-Threading & Closed-Loop Learning

Now show off why an SMS/WhatsApp sidekick beats a passive dashboard:

1. **Agent Proactive Morning Brief (pushes to BOTH Kenneth & Hans on WhatsApp):**
   In a terminal, trigger the scheduled morning brief agent:
   ```bash
   just org-brief "$ORG_ID"
   ```
   - Both **Kenneth** and **Hans** immediately receive personalized `Acme AB` morning briefs on WhatsApp summarizing open commitments and team items!

2. **Agent Proactive Due-Soon Check-In & Renegotiation:**
   Trigger the agent due-soon check-in nudge:
   ```bash
   just org-remind "$ORG_ID" 7
   ```
   - **Hans** receives a proactive WhatsApp check-in on `C-XXXX` (*"Coming up on … Reply ON TRACK C-XXXX, DONE C-XXXX, or EXTEND C-XXXX <new date>"*).
   - **Hans replies on WhatsApp:**
     > `ON TRACK C-XXXX`
     *(or test deadline renegotiation: `EXTEND C-XXXX next Monday`!)*

3. **Multi-Thread Memory + Shared Team Status:**
   - **Kenneth texts on WhatsApp:**
     > `What is cooking?`
     → Sees `Acme AB`'s live commitment `C-XXXX` owned by Hans!
   - **Hans starts two threads at once on WhatsApp:**
     > `Send Q1 board pack to Nordea`
     > `NEW: Migrate staging cluster to Berlin region`
     > `STATUS`
     > `BACK TO Nordea`
     → Shows effortless multi-topic parking and resumption inside a single WhatsApp chat!

4. **Close the Loop & Feed Continuous Distil Learning:**
   - **Hans texts on WhatsApp:**
     > `LATE C-XXXX waited two days on external legal vendor`
   - **Next high-stakes fixed-deadline promise (learns immediately from that slip!):**
     > `Hans will submit the BaFin regulatory audit by Friday, fixed legal cutoff, external vendor sign-off pending`
     → Local `Qwen3.5-4B` factors in `Acme AB`'s recent vendor slip, flags **`LOW`**, and **never suggests moving the fixed regulatory Friday cutoff**—recommending scope/capacity adjustments instead.
   - **Inspect live captured learning dataset (ready for Distil Labs retraining):**
     ```bash
     curl -s http://127.0.0.1:3001/api/v1/learning-dataset | python3 -m json.tool
     ```
