"""Train the first MLX adapter with the same non-thinking prefix used in evaluation."""
from pathlib import Path
from types import SimpleNamespace
import json
import os
import sys

# Short Metal command buffers keep the display GPU responsive during backprop.
os.environ.setdefault("MLX_MAX_OPS_PER_BUFFER", "8")
os.environ.setdefault("MLX_MAX_MB_PER_BUFFER", "128")
import numpy as np
from mlx_lm import load
from mlx_lm.lora import CONFIG_DEFAULTS, train_model

root = Path(__file__).resolve().parent
base_path = sys.argv[1]
model, tokenizer = load(base_path)

# The first 31 blocks are frozen. Keep their gated-delta recurrence on the
# inference kernel, which avoids retaining one recurrent state per input token.
assert len(model.layers) == 32 and not model.layers[-1].is_linear
set_model_mode = model.train
def set_adapter_mode(mode=True):
    set_model_mode(mode)
    for block in model.layers[:-1]:
        block.eval()
    return model

object.__setattr__(model, "train", set_adapter_mode)

class ForecastDataset:
    def __init__(self, path):
        self.records = []
        for line in path.read_text().splitlines():
            messages = json.loads(line)["messages"]
            assert [m["role"] for m in messages] == ["system","user","assistant"]
            rendered = tokenizer.apply_chat_template(messages[:-1], tokenize=False, add_generation_prompt=True, enable_thinking=False)
            prompt = tokenizer.encode(rendered, add_special_tokens=False)
            completion = tokenizer.encode(messages[-1]["content"], add_special_tokens=False) + [tokenizer.eos_token_id]
            self.records.append((prompt + completion, len(prompt)))

    def __len__(self):
        return len(self.records)

    def __getitem__(self, i):
        return self.records[i]

    def process(self, record):
        return record

train = ForecastDataset(root / "training-data/train.jsonl")
valid = ForecastDataset(root / "training-data/valid.jsonl")
assert len(train)==300 and len(valid)==28
longest = max(len(tokens) for dataset in (train, valid) for tokens, _ in dataset.records)
assert longest <= 2048
print(f"300 training rows, 28 held-out generator rows, longest sequence {longest}",flush=True)
np.random.seed(114)
args = dict(CONFIG_DEFAULTS)
args.update(model=base_path, train=True, data=str(root / "training-data"), seed=114,
            num_layers=1, batch_size=1, grad_accumulation_steps=4,
            iters=600, val_batches=28, learning_rate=5e-5,
            lora_parameters={"rank":16,"dropout":0.0,"scale":4.0}, mask_prompt=True,
            steps_per_report=20, steps_per_eval=300, save_every=40, max_seq_length=2048,
            adapter_path=str(root / "local-adapter"))
train_model(SimpleNamespace(**args), model, train, valid)
