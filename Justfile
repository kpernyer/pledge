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
      just test           Run fmt check, clippy (-D warnings), and all 31 unit/negative/proptest tests\n\
      just clean          Clean Cargo build artifacts and temporary eval outputs\n\
      just sim            Start the local interactive SMS simulator (no Vonage needed)\n\
      just serve          Start the Axum server (Vonage webhooks + /api/v1/forecast)\n\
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

# Run the local interactive SMS simulator (uses PLEDGE_MODEL_BACKEND from .env)
sim from="+46701234567":
    cargo run --quiet --bin pledge -- sim --from {{from}}

# Run the interactive SMS simulator against the live local Qwen3.5-4B server (127.0.0.1:8080)
sim-local from="+46701234567" model="/private/tmp/macathon-model-Qwen3.5-4B" url="http://127.0.0.1:8080/v1":
    cargo run --quiet --bin pledge -- --model-backend openai-compat --model-url {{url}} --model-name {{model}} sim --from {{from}}

# Start the HTTP webhook server (uses Vonage SMS when configured in .env)
serve:
    cargo run --bin pledge -- serve

# Export closed commitments as anonymized JSONL learning traces
export-traces output="server/data/traces.jsonl":
    cargo run --bin pledge -- export-traces --output {{output}}

# Run a class-stratified benchmark (override limit=189 for full frozen D5 set)
bench limit="16" backends="heuristic,local-base-saved,gemini,jev,eevo-sys1,eevo-cb":
    python3 model/eval/run_benchmark.py --limit {{limit}} --workers 4 --backends {{backends}}
