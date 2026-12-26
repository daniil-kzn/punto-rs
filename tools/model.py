"""Rebuild from the two FrequencyWords 2018 files listed in data/NOTICE.md."""
import hashlib
from collections import Counter
from pathlib import Path
import re
import struct
import sys

ROOT = Path(__file__).resolve().parents[1]
SIZE = 150_000
DIGESTS = {
    "en": "7fea67ab954e2c01df6c608c9826e594cf36f8823b3243554f88245fb75dc506",
    "ru": "32dfd94138aea2667ec455dcc8512029e39bd4b8ea70b09410d569b69d511a30",
}
ALPHABET = "abcdefghijklmnopqrstuvwxyzабвгдежзийклмнопрстуфхцчшщъыьэюяё^$"
CODES = {c: i for i, c in enumerate(ALPHABET, 1)}
CREDIT = "# FrequencyWords 2018, Hermit Dave / OpenSubtitles · CC BY-SA 4.0 · see data/NOTICE.md\n"

def read(lang):
    data = Path(sys.argv[1], lang + ".txt").read_bytes()
    if hashlib.sha256(data).hexdigest() != DIGESTS[lang]:
        raise ValueError(f"{lang}: unexpected source file")
    letters = re.compile(r"[a-z]{1,32}" if lang == "en" else r"[а-яё]{1,32}")
    seen = set()
    for line in data.decode().splitlines():
        word, _, count = line.rpartition(" ")
        if letters.fullmatch(word) and word not in seen:
            yield word, int(count)
            seen.add(word)
            if len(seen) == SIZE + 30000:
                break

def generate():
    grams = Counter()
    with (ROOT / "data/frequency.txt").open("w", encoding="utf-8") as freq, \
         (ROOT / "tests/samples.txt").open("w", encoding="utf-8") as samples:
        freq.write(CREDIT)
        samples.write(CREDIT)
        for lang in DIGESTS:
            rows = list(read(lang))
            assert len(rows) == SIZE + 30000
            # Calibration and validation use different ranks, 1000 per stratum.
            for label, start in [("common", 0), ("rare", SIZE)]:
                for split, offset in [("dev", 3), ("test", 16), ("audit", 24)]:
                    for word, _ in rows[start+offset:start+30000:30]:
                        samples.write(f"{split} {label} {lang} {word}\n")
            for word, count in rows[:SIZE]:
                # Compress the count, limiting the influence of frequent words.
                weight = count.bit_length()
                freq.write(f"{word} {weight}\n")
                key = 0
                for i, char in enumerate("^" + word + "$"):
                    key = ((key << 6) | CODES[char]) & 0xffffff
                    for n in range(2, min(4, i+1)+1):
                        grams[key & ((1 << (6*n))-1)] += weight
    with (ROOT / "data/grams.bin").open("wb") as out:
        for key, count in sorted(grams.items()):
            out.write(struct.pack("<I", key << 8 | count.bit_length()))
    print(len(grams), "letter groups")

if __name__ == "__main__":
    generate()
