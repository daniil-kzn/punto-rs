"""Measure unchanged and recovered words separately on reproducible samples."""
import argparse
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
EN = "qwertyuiop[]asdfghjkl;'zxcvbnm,./`"
RU = "йцукенгшщзхъфывапролджэячсмитьбю.ё"
FLIP = str.maketrans(EN + RU, RU + EN)
parser = argparse.ArgumentParser()
parser.add_argument("binary", type=Path, nargs="?", default=ROOT / "dist/punto-rs")
parser.add_argument("--split", choices=["dev", "test", "audit"], default="test")
parser.add_argument("--config", type=Path, default=ROOT / "data/preferences.txt")
parser.add_argument("--errors", type=int, default=0)
args = parser.parse_args()
samples = {}
for line in (ROOT / "tests/samples.txt").read_text().splitlines():
    if line.startswith("#"):
        continue
    split, kind, lang, word = line.split()
    if split == args.split:
        samples.setdefault((kind, lang), []).append(word)
assert len(samples) == 4 and all(len(words) == 1000 for words in samples.values())

def measure(words):
    inputs = words + [word.translate(FLIP) for word in words]
    result = subprocess.check_output(
        [args.binary.resolve(), "--check", *inputs], text=True,
        env=dict(os.environ, PUNTO_CONFIG=str(args.config.resolve()))
    ).splitlines()
    assert len(result) == len(inputs)
    false = [(w, r) for w, r in zip(words, result) if w != r]
    missed = [(w, r) for w, r in zip(words, result[len(words):]) if w != r]
    if args.errors:
        print("false", false[:args.errors], "missed", missed[:args.errors])
    return len(false), len(words) - len(missed)

print(args.split, "false switches / recovered / count per direction")
totals = [0, 0, 0]
for key, words in samples.items():
    metrics = [*measure(words), len(words)]
    print(*key, *metrics)
    totals = [a + b for a, b in zip(totals, metrics)]
print("total", *totals)
