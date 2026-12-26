"""Reproducible one-edit probes. Count exact repairs and unintended third variants."""
from pathlib import Path
import os
import subprocess
import sys

project = Path(__file__).resolve().parents[1]
binary = Path(sys.argv[1]).resolve() if len(sys.argv)>1 else project/"dist/punto-rs"
words = {"en": [], "ru": []}
for line in (project/"data/frequency.txt").read_text().splitlines()[1:]:
    word = line.split()[0]
    group = words["en" if word.isascii() else "ru"]
    if 5 <= len(word) <= 12 and len(group)<200 and len(set(word))==len(word):
        group.append(word)
    if all(len(g)==200 for g in words.values()):
        break
original = words["en"]+words["ru"]
assert len(original)==400
def neighbor(w):
    rows = ["qwertyuiop", "asdfghjkl", "zxcvbnm", "йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю", "ёе"]
    row = next(row for row in rows if w[1] in row)
    i = row.index(w[1])
    return w[:1] + row[i + 1 if i+1 < len(row) else i-1] + w[2:]

for label, change in [
    ("transpose",lambda w:w[0]+w[2]+w[1]+w[3:]),
    ("missing",lambda w:w[:2]+w[3:]),
    ("extra",lambda w:w[:2]+w[1:]),
    ("neighbor", neighbor),
]:
    typed = list(map(change,original))
    results = subprocess.check_output([binary,"--check",*typed],text=True,
        env=dict(os.environ,PUNTO_CONFIG=str(project/"data/preferences.txt"))).splitlines()
    assert len(results)==len(typed)
    exact=sum(a==b for a,b in zip(results,original))
    changed=sum(a!=b for a,b in zip(results,typed))
    print(label,len(typed),"exact",exact,"unchanged",len(typed)-changed,"other",changed-exact)
