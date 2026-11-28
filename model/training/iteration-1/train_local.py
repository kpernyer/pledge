"""Train the final Qwen block on cached, frozen-prefix activations on Apple GPU."""
import hashlib
import json
import os
import sys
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

root = Path(__file__).resolve().parent
model_path = Path(sys.argv[1]).resolve()
model, tokenizer = load(str(model_path))
text = model.model
layers = model.layers
assert len(layers) == 32 and not layers[-1].is_linear
assert model.language_model.args.tie_word_embeddings
model.freeze()
model.eval()

adapter = root / "local-adapter"
adapter.mkdir(exist_ok=True)
params = {"rank": 16, "scale": 4.0, "dropout": 0.0}
config = dict(model=str(model_path), fine_tune_type="lora", num_layers=1,
              lora_parameters=params, seed=114, batch_size=1, grad_accumulation_steps=4,
              epochs=2, optimizer="adam", learning_rate=5e-5, mask_prompt=True)
(adapter / "adapter_config.json").write_text(json.dumps(config, indent=2) + "\n")

# Reuse only activations from this exact frozen model and token sequence.
fingerprint = hashlib.sha256()
for weight in sorted(model_path.glob("*.safetensors")):
    stat = weight.stat()
    fingerprint.update(f"{weight.resolve()}:{stat.st_size}:{stat.st_mtime_ns}".encode())
cache_dir = Path(tempfile.gettempdir()) / ("macathon-qwen-prefix-v1-" + fingerprint.hexdigest()[:16])
cache_dir.mkdir(exist_ok=True)


def cache_example(messages):
    assert [m["role"] for m in messages] == ["system", "user", "assistant"]
    prompt = tokenizer.apply_chat_template(messages[:-1], tokenize=False,
                                          add_generation_prompt=True, enable_thinking=False)
    prefix = tokenizer.encode(prompt, add_special_tokens=False)
    response = tokenizer.encode(messages[-1]["content"], add_special_tokens=False) + [tokenizer.eos_token_id]
    inputs = (prefix + response)[:-1]
    key = hashlib.sha256(np.asarray(inputs, dtype="<i4").tobytes()).hexdigest()
    path = cache_dir / (key + ".safetensors")
    if not path.exists():
        caches = model.language_model.make_cache()
        pieces = []
        for pos in range(0, len(inputs), 128):
            h = text.embed_tokens(mx.array([inputs[pos:pos + 128]]))
            fa = create_attention_mask(h, caches[text.fa_idx])
            ssm = create_ssm_mask(h, caches[text.ssm_idx])
            for j, block in enumerate(layers[:-1]):
                h = block(h, mask=ssm if block.is_linear else fa, cache=caches[j])
                if (j + 1) % 4 == 0:
                    mx.eval(h)
            mx.eval(h)
            pieces.append(h)
        tmp = path.with_suffix(".tmp.safetensors")
        mx.save_safetensors(str(tmp), {"hidden": mx.concatenate(pieces, axis=1)})
        tmp.replace(path)
    return path, len(prefix) - 1, mx.array(response)


def dataset(name, expected):
    material = [json.loads(line)["messages"] for line in (root / "training-data" / name).read_text().splitlines()]
    assert len(material) == expected
    records = []
    for index, messages in enumerate(material, 1):
        records.append(cache_example(messages))
        if index % 25 == 0 or index == expected:
            print(f"{name} cached {index}/{expected}", flush=True)
    return records


train = dataset("train.jsonl", 300)
valid = dataset("valid.jsonl", 28)
mx.random.seed(114)
linear_to_lora_layers(model, 1, params)
block = layers[-1]
opt = optim.Adam(learning_rate=config["learning_rate"])


def loss_fn(h, start, targets):
    h = block(h, mask="causal")
    output = text.embed_tokens.as_linear(text.norm(h[:, start:]))[0]
    assert output.shape[0] == targets.size
    return nn.losses.cross_entropy(output.astype(mx.float32), targets, reduction="mean")


loss_and_grad = nn.value_and_grad(block, loss_fn)


def example(record):
    path, start, targets = record
    return mx.load(str(path))["hidden"], start, targets


def validate():
    total, count = 0.0, 0
    for record in valid:
        h, start, targets = example(record)
        total += loss_fn(h, start, targets).item() * targets.size
        count += targets.size
    return total / count


# Keep optimizer moments for exact recovery between completed updates.
state_signature = hashlib.sha256((json.dumps(config, sort_keys=True) + fingerprint.hexdigest()).encode())
state_signature.update((root / "training-data/train.jsonl").read_bytes())
state_path = cache_dir / ("training-" + state_signature.hexdigest()[:16] + ".safetensors")
updates = 0
if state_path.exists():
    saved = mx.load(str(state_path))
    updates = int(saved.pop("updates").item())
    model.load_weights([(k[6:], v) for k, v in saved.items() if k.startswith("model.")], strict=False)
    opt.state = tree_unflatten([(k[4:], v) for k, v in saved.items() if k.startswith("opt.")])
    print(f"Resumed after {updates} updates", flush=True)


def save(done):
    weights = dict(tree_flatten(model.trainable_parameters()))
    state = {"model." + k: v for k, v in weights.items()}
    state.update({"opt." + k: v for k, v in tree_flatten(opt.state)})
    state["updates"] = mx.array(done)
    tmp = state_path.with_suffix(".tmp.safetensors")
    mx.save_safetensors(str(tmp), state)
    tmp.replace(state_path)
    mx.save_safetensors(str(adapter / "adapters.safetensors"), weights)


if updates == 0:
    print(f"Initial validation loss {validate():.4f}", flush=True)
for epoch in range(2):
    order = np.random.default_rng(114 + epoch).permutation(len(train))
    for start in range(0, len(order), 4):
        step = epoch * 75 + start // 4 + 1
        if step <= updates:
            continue
        total_loss, accum = 0.0, None
        for idx in order[start:start + 4]:
            loss, grad = loss_and_grad(*example(train[idx]))
            accum = grad if accum is None else tree_map(lambda a, b: a + b, accum, grad)
            mx.eval(loss, accum)
            total_loss += loss.item()
        opt.update(block, tree_map(lambda g: g / 4, accum))
        mx.eval(block.trainable_parameters(), opt.state)
        if step % 5 == 0:
            save(step)
            print(f"Update {step}/150, batch loss {total_loss / 4:.4f}", flush=True)
        if step % 75 == 0:
            print(f"Epoch {epoch + 1} validation loss {validate():.4f}", flush=True)
print("Completed two epochs on 300 training rows", flush=True)
