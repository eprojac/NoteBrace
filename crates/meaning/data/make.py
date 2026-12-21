#!/usr/bin/env python3
"""Makes words.bin and words.txt from the model "potion-base-2M".

    make.py FOLDER     FOLDER holds model.safetensors and vocab.txt

Both files come from https://huggingface.co/minishlab/potion-base-2M (MIT licence, see NOTICE):

    f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8  model.safetensors
    1394523a67ddd404a825428018c0582a6998bcfa044ecbcbf1f4d71adb94c61c  vocab.txt

The model is a table with one row of numbers for each piece of a word. words.bin holds how many
numbers a row has (four bytes, little endian) and then the rows, each number rounded to one byte.
The common factor is left out, because only directions are compared. words.txt names the rows.
Rows for other letters than a to z are left out: what is searched for with this is English.
"""

import array
import hashlib
import json
import pathlib
import re
import struct
import sys

SUMS = {
    "model.safetensors": "f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8",
    "vocab.txt": "1394523a67ddd404a825428018c0582a6998bcfa044ecbcbf1f4d71adb94c61c",
}

# Everyday words that are left out, because packaging/check-names.sh takes them for the name of a product.
CHECK = pathlib.Path(__file__).parents[3] / "packaging/check-names.sh"
LEFT_OUT = set(re.search(r"anywhere='(.*?)'", CHECK.read_text(), re.S)[1].replace("+", "").split())


def main() -> None:
    source, target = pathlib.Path(sys.argv[1]), pathlib.Path(__file__).parent
    files = {name: (source / name).read_bytes() for name in SUMS}
    for name, wanted in SUMS.items():
        if hashlib.sha256(files[name]).hexdigest() != wanted:
            sys.exit(f"{name} is not the file this was made for")
    model = files["model.safetensors"]
    (length,) = struct.unpack("<Q", model[:8])
    table = json.loads(model[8 : 8 + length])["embeddings"]
    start, end = table["data_offsets"]
    numbers = array.array("f", model[8 + length + start : 8 + length + end])
    if sys.byteorder == "big":
        numbers.byteswap()
    scale = 127 / max(map(abs, numbers))
    size = table["shape"][1]
    rows = files["vocab.txt"].decode().splitlines()
    kept = [(i, name) for i, name in enumerate(rows) if name.isascii() and name not in LEFT_OUT]
    rounded = array.array("b", (round(n * scale) for i, _ in kept for n in numbers[i * size : (i + 1) * size]))
    (target / "words.bin").write_bytes(struct.pack("<I", size) + rounded.tobytes())
    (target / "words.txt").write_text("".join(f"{name}\n" for _, name in kept))


main()
