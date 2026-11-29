#!/usr/bin/env python3
"""Train Qwen3.5-4B LoRA on the 226-row label-only v2 split with cached frozen-prefix activations."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import tempfile
from pathlib import Path

os.environ.setdefault("MLX_MAX_OPS_PER_BUFFER", "8")
os.environ.setdefault("MLX_MAX_MB_PER_BUFFER", "128")

import mlx.core as mx
import mlx.nn as nn
import mlx.optimizers as optim
import numpy as np
from mlx.utils import tree_flatten, tree_map, tree_unflatten
from mlx_lm import load
from mlx_lm.models.base import create_attention_mask, create_ssm_mask
from mlx_lm.tuner.utils import linear_to_lora_layers


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("model", type=Path)
    parser.add_argument("--num-layers", type=int, default=4, help="Number of top blocks to adapt (default: 4)")
    parser.add_argument("--epochs", type=int, default=3)
    parser.add_argument("--lr", type=float, default=5e-5)
    parser.add_argument("--output", type=Path, default=Path(__file__).resolve().parent / "local-adapter")
    args = parser.parse_args()

    root = Path(__file__).resolve().parent
    model_path = args.model.resolve()
    model, tokenizer = load(str(model_path))
    text = model.model
    layers = model.layers
    n_total = len(layers)
    k = args.num_layers
    assert 1 <= k <= 8 and n_total == 32

    model.freeze()
    model.eval()

    adapter_dir = args.output
    adapter_dir.mkdir(parents=True, exist_ok=True)
    params = {"rank": 16, "scale": 4.0, "dropout": 0.0}
    config = {
        "model": str(model_path),
        "fine_tune_type": "lora",
        "num_layers": k,
        "lora_parameters": params,
        "seed": 114,
        "batch_size": 1,
        "grad_accumulation_steps": 4,
        "epochs": args.epochs,
        "optimizer": "adam",
        "learning_rate": args.lr,
        "mask_prompt": True,
    }
    (adapter_dir / "adapter_config.json").write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")

    fingerprint = hashlib.sha256()
    for weight in sorted(model_path.glob("*.safetensors")):
        stat = weight.stat()
        fingerprint.update(f"{weight.resolve()}:{stat.st_size}:{stat.st_mtime_ns}:top{k}".encode())
    cache_dir = Path(tempfile.gettempdir()) / f"macathon-qwen-v2label-top{k}-{fingerprint.hexdigest()[:14]}"
    cache_dir.mkdir(exist_ok=True)

    frozen_layers = layers[:-k]

    def cache_example(messages: list[dict[str, str]]):
        assert [m["role"] for m in messages] == ["system", "user", "assistant"]
        prompt = tokenizer.apply_chat_template(
            messages[:-1],
            tokenize=False,
            add_generation_prompt=True,
            enable_thinking=False,
        )
        prefix = tokenizer.encode(prompt, add_special_tokens=False)
        response = tokenizer.encode(messages[-1]["content"], add_special_tokens=False) + [tokenizer.eos_token_id]
        inputs = (prefix + response)[:-1]
        key = hashlib.sha256(np.asarray(inputs, dtype="<i4").tobytes()).hexdigest()
        path = cache_dir / f"{key}.safetensors"
        if not path.exists():
            caches = model.language_model.make_cache()
            pieces = []
            for pos in range(0, len(inputs), 128):
                h = text.embed_tokens(mx.array([inputs[pos : pos + 128]]))
                fa = create_attention_mask(h, caches[text.fa_idx])
                ssm = create_ssm_mask(h, caches[text.ssm_idx])
                for j, block in enumerate(frozen_layers):
                    h = block(h, mask=ssm if block.is_linear else fa, cache=caches[j])
                    if (j + 1) % 4 == 0:
                        mx.eval(h)
                mx.eval(h)
                pieces.append(h)
            tmp = path.with_suffix(".tmp.safetensors")
            mx.save_safetensors(str(tmp), {"hidden": mx.concatenate(pieces, axis=1)})
            tmp.replace(path)
        return path, len(prefix) - 1, mx.array(response)

    def load_split(path: Path) -> list:
        material = [json.loads(line)["messages"] for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
        records = []
        for idx, messages in enumerate(material, 1):
            records.append(cache_example(messages))
            if idx % 25 == 0 or idx == len(material):
                print(f"{path.name} cached {idx}/{len(material)}", flush=True)
        return records

    train_records = load_split(root / "dataset/train.jsonl")
    valid_records = load_split(root / "valid.jsonl")

    mx.random.seed(114)
    linear_to_lora_layers(model, k, params)
    trainable_blocks = layers[-k:]
    # The inference-only gated-delta Metal kernel has no backward pass.
    # MLX's training mode selects its differentiable implementation.
    for block in trainable_blocks:
        block.train()
    opt = optim.Adam(learning_rate=args.lr)

    def forward_top(h, start, targets):
        ssm = create_ssm_mask(h, None)
        for block in trainable_blocks:
            h = block(h, mask=ssm if block.is_linear else "causal", cache=None)
        logits = text.embed_tokens.as_linear(text.norm(h[:, start:]))[0]
        assert logits.shape[0] == targets.size
        return nn.losses.cross_entropy(logits.astype(mx.float32), targets, reduction="mean")

    loss_and_grad = nn.value_and_grad(model, forward_top)

    def load_example(rec):
        path, start, targets = rec
        return mx.load(str(path))["hidden"], start, targets

    def eval_valid() -> tuple[float, int]:
        total_loss, total_toks, exact = 0.0, 0, 0
        for rec in valid_records:
            h, start, targets = load_example(rec)
            ssm = create_ssm_mask(h, None)
            out_h = h
            for block in trainable_blocks:
                out_h = block(out_h, mask=ssm if block.is_linear else "causal", cache=None)
            logits = text.embed_tokens.as_linear(text.norm(out_h[:, start:]))[0]
            loss = nn.losses.cross_entropy(logits.astype(mx.float32), targets, reduction="mean")
            mx.eval(loss, logits)
            total_loss += loss.item() * targets.size
            total_toks += targets.size
            pred_ids = mx.argmax(logits, axis=-1).tolist()
            if pred_ids == targets.tolist():
                exact += 1
        return total_loss / total_toks, exact

    init_loss, init_exact = eval_valid()
    print(f"Initial valid loss={init_loss:.4f}, exact={init_exact}/{len(valid_records)}", flush=True)

    best_val_loss = float("inf")
    steps_per_epoch = (len(train_records) + 3) // 4
    step = 0
    for epoch in range(args.epochs):
        order = np.random.default_rng(114 + epoch).permutation(len(train_records))
        for start_idx in range(0, len(order), 4):
            batch_indices = order[start_idx : start_idx + 4]
            step += 1
            batch_loss = 0.0
            accum = None
            for idx in batch_indices:
                loss, grad = loss_and_grad(*load_example(train_records[idx]))
                accum = grad if accum is None else tree_map(lambda a, b: a + b, accum, grad)
                mx.eval(loss, accum)
                batch_loss += loss.item()
            opt.update(model, tree_map(lambda g: g / len(batch_indices), accum))
            mx.eval(model.trainable_parameters(), opt.state)
            if step % 15 == 0:
                print(f"Epoch {epoch + 1} step {step}/{args.epochs * steps_per_epoch} train_loss={batch_loss / len(batch_indices):.4f}", flush=True)

        val_loss, val_exact = eval_valid()
        print(f"Epoch {epoch + 1} valid loss={val_loss:.4f}, exact={val_exact}/{len(valid_records)}", flush=True)
        if val_loss <= best_val_loss:
            best_val_loss = val_loss
            weights = dict(tree_flatten(model.trainable_parameters()))
            mx.save_safetensors(str(adapter_dir / "adapters.safetensors"), weights)

    print(f"Saved best validation adapter (val_loss={best_val_loss:.4f}) to {adapter_dir}", flush=True)


if __name__ == "__main__":
    main()
