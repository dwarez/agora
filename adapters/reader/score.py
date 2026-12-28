import json
import re
import sys

import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer


class Model:
    def __init__(self, path):
        options = ort.SessionOptions()
        options.intra_op_num_threads = 2
        self.session = ort.InferenceSession(
            f"{path}/onnx/model.onnx", sess_options=options, providers=["CPUExecutionProvider"]
        )
        self.tokenizer = Tokenizer.from_file(f"{path}/tokenizer.json")
        self.tokenizer.enable_truncation(max_length=512, strategy="only_second")
        self.tokens = 0

    def score(self, query, passage):
        pair = self.tokenizer.encode(query, passage)
        self.tokens += len(pair.ids)
        inputs = {
            "input_ids": np.array([pair.ids], dtype=np.int64),
            "attention_mask": np.array([pair.attention_mask], dtype=np.int64),
            "token_type_ids": np.array([pair.type_ids], dtype=np.int64),
        }
        return float(np.asarray(self.session.run(["logits"], inputs)[0]).item())


def sections(text):
    blocks = re.split(r"\n\s*\n", text.strip(), maxsplit=8)
    if len(blocks) > 1 and blocks[0].startswith("#") and "\n" not in blocks[0]:
        title = blocks.pop(0) + "\n"
        return [title + part for part in blocks]
    return blocks


def main():
    query, items = json.load(sys.stdin)
    ranker = Model("rank")
    best = max(
        range(len(items)),
        key=lambda i: ranker.score(query, items[i][0] + "\n" + items[i][1]),
    )
    reader = Model("support")
    margin = max(reader.score(query, part) for part in sections(items[best][1]))
    json.dump(
        {"index": best, "margin": margin, "tokens": ranker.tokens + reader.tokens},
        sys.stdout,
        allow_nan=False,
    )


if __name__ == "__main__":
    main()
