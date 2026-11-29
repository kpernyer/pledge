# Pledge — Hackathon task runner
# Run `just` or `just explain` to see what Pledge does and how to run it.

set dotenv-load := true

default:
    @just --list

# Explain why Pledge exists, its three systems, and how to run it
explain:
    @printf "\n\
    PLEDGE — Private, local-model commitment reality-check over plain SMS\n\
    =====================================================================\n\
    \n\
    Systems within the system:\n\
      VAULT/        Obsidian knowledge base (ADRs, benchmarks, daily logs)\n\
      interaction/  Vonage Messages API v1 (SMS) + stdout sim behind Transport trait\n\
      server/       Strict Rust domain types, ledger, forgiving 3-turn SMS dialog, Axum webhooks\n\
      model/        Local Qwen3.5-4B inference, Distil training, frozen 189-row D5 benchmark & eval\n\
    \n\
    Common commands:\n\
      just build          Build the Rust workspace\n\
      just test           Run fmt check, clippy (-D warnings), and all 74 unit/negative/proptest tests\n\
      just security       Run cargo-audit (RustSec CVEs) + cargo-deny (advisories & sources)\n\
      just coverage       Run cargo-llvm-cov line/function coverage summary across the workspace\n\
      just docs           Build rustdoc for all 5 crates with warnings denied\n\
      just deps           Check duplicate dependencies and verify pure-Rust Turso (no libsqlite3-sys)\n\
      just release-check  Run the full pre-demo gate (test + security + docs + deps + coverage)\n\
      just clean          Clean Cargo build artifacts and temporary eval outputs\n\
      just sim            Start the local interactive SMS simulator (no Vonage needed)\n\
      just serve          Start the Axum server (Vonage webhooks + /api/v1/forecast)\n\
      just org-watch ID   Open a live auto-refreshing terminal view for a mini-organisation\n\
      just org-join ...   Enroll a phone + name into a mini-organisation via the running server\n\
      just export-traces  Export closed SMS outcomes as JSONL for continuous learning\n\
      just bench          Run a 16-row stratified benchmark across live backends\n\
    \n"

# Remove Cargo build artifacts and temporary local eval outputs
clean:
    cargo clean
    rm -rf model/eval/results

# Build the entire Rust workspace
build:
    cargo build --workspace

# Run formatting check, strict pedantic Clippy, and all contract/negative/property tests
test:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace

# Security cluster: RustSec CVE audit + full 4-gate cargo-deny check (advisories, bans, licenses, sources)
security:
    cargo audit
    cargo deny check

# Coverage cluster: LLVM line/region/function coverage summary across all 5 workspace crates
coverage:
    cargo llvm-cov --workspace --summary-only

# Coverage cluster (HTML): generate browsable HTML coverage report in target/llvm-cov/html/index.html
coverage-html:
    cargo llvm-cov --workspace --html

# Documentation cluster: verify zero rustdoc warnings or broken intra-doc links
docs:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

# Dependency hygiene cluster: inspect duplicate crates and enforce pure-Rust Turso (zero libsqlite3-sys)
deps:
    cargo tree --duplicates
    @if cargo tree | grep -q "libsqlite3-sys"; then echo "ERROR: C libsqlite3-sys leaked into dependency graph"; exit 1; else echo "OK: pure-Rust Turso confirmed (zero libsqlite3-sys)"; fi

# Full pre-demo handoff gate: fmt + clippy + tests + security + docs + deps + coverage
release-check: test security docs deps coverage

# Run the local interactive SMS simulator (uses PLEDGE_MODEL_BACKEND from .env)
sim from="+46701234567":
    cargo run --quiet --bin pledge -- sim --from {{from}}

# Run the interactive SMS simulator against the live local Qwen3.5-4B server (127.0.0.1:8080)
sim-local from="+46701234567" model="/private/tmp/macathon-model-Qwen3.5-4B" url="http://127.0.0.1:8080/v1":
    cargo run --quiet --bin pledge -- --model-backend openai-compat --model-url {{url}} --model-name {{model}} sim --from {{from}}

# Run the interactive SMS simulator strictly offline against local Qwen3.5-4B (zero cloud calls)
sim-offline from="+46701234567" model="/private/tmp/macathon-model-Qwen3.5-4B" url="http://127.0.0.1:8080/v1":
    PLEDGE_OFFLINE=true cargo run --quiet --bin pledge -- --model-backend openai-compat --model-url {{url}} --model-name {{model}} sim --from {{from}}

# Start the HTTP webhook server on port 3001 (matches PLEDGE_SERVER_URL in .env)
serve bind="0.0.0.0:3001":
    cargo run --bin pledge -- serve --bind {{bind}}

# Wipe local TursoDB ledger to start a clean rehearsal from 0
reset-db:
    rm -f server/data/pledge.db server/data/pledge.db-wal server/data/pledge.db-shm
    @echo "Cleared server/data/pledge.db — ready to start from 0."

# SMS iteration profile. Uses the original SMS ledger and the Jev key from .env.
serve-sms-iteration ledger="server/data/ledger.json":
    cargo run --quiet --bin pledge -- --sms-jev --ledger-path "{{ledger}}" serve --vonage-channel sms

# Export closed commitments as anonymized JSONL learning traces
export-traces output="server/data/traces.jsonl":
    cargo run --bin pledge -- export-traces --output {{output}}

# Create a mini-organisation on the running server
org-create name server="http://127.0.0.1:3001":
    cargo run --quiet --bin pledge -- org --server {{server}} create "{{name}}"

# Join a mini-organisation from the command line
org-join org_id phone name server="http://127.0.0.1:3001":
    cargo run --quiet --bin pledge -- org --server {{server}} join {{org_id}} --phone {{phone}} --name "{{name}}"

# Join a mini-organisation with Vonage 2FA OTP verification
org-join-2fa org_id phone name server="http://127.0.0.1:3001":
    cargo run --quiet --bin pledge -- org --server {{server}} join {{org_id}} --phone {{phone}} --name "{{name}}" --2fa

# Open a live auto-refreshing terminal view for a mini-organisation
org-watch org_id server="http://127.0.0.1:3001":
    cargo run --quiet --bin pledge -- org --server {{server}} watch {{org_id}}

# Join the live server session from your terminal (shares org memory with WhatsApp/SMS users)
org-chat phone="+46701234567" server="http://127.0.0.1:3001":
    cargo run --quiet --bin pledge -- org --server {{server}} chat --phone {{phone}}

# Open a live server-wide monitor showing ALL incoming & outgoing messages across all channels
monitor server="http://127.0.0.1:3001":
    cargo run --quiet --bin pledge -- monitor --server {{server}}

# Trigger proactive Agent Morning Brief across all verified members of an organisation
org-brief org_id server="http://127.0.0.1:3001":
    curl -sS -X POST "{{server}}/api/v1/orgs/{{org_id}}/morning-brief" | python3 -m json.tool

# Trigger proactive Agent Due-Soon Check-In reminders for an organisation
org-remind org_id horizon="7" server="http://127.0.0.1:3001":
    curl -sS -X POST "{{server}}/api/v1/orgs/{{org_id}}/reminders" -H "Content-Type: application/json" -d '{"horizon_days": {{horizon}}}' | python3 -m json.tool

# Render the 5-page Marp slide deck (DEMO/Presentation.md -> DEMO/Presentation.pdf)
deck:
    CHROME_PATH="${CHROME_PATH:-$(ls -d "$HOME"/Library/Caches/ms-playwright/chromium-*/chrome-mac-*/"Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing" 2>/dev/null | head -n 1)}" npx -y @marp-team/marp-cli DEMO/Presentation.md --html --pdf -o DEMO/Presentation.pdf

# Run a class-stratified benchmark (override limit=189 for full frozen D5 set)
bench limit="16" backends="heuristic,local-base-saved,gemini,jev,eevo-sys1,eevo-cb":
    python3 model/eval/run_benchmark.py --limit {{limit}} --workers 4 --backends {{backends}}
