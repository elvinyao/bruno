#!/usr/bin/env python3
"""Recount the parity checklist and rewrite the totals table.

Counts 已有 / 部分 / 缺失 rows in docs/rust-port/checklist/*.md and updates
the per-file rows and the total row in docs/rust-port/parity-checklist.md.
Prints [已有, 部分, 缺失]. Run from anywhere: python3 native/tools/checklist_totals.py
"""
import glob
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SUMMARY = ROOT / "docs/rust-port/parity-checklist.md"
STATES = ("已有", "部分", "缺失")


def main():
    text = SUMMARY.read_text(encoding="utf-8")
    total = [0, 0, 0]
    rows = 0
    for path in sorted(glob.glob(str(ROOT / "docs/rust-port/checklist/*.md"))):
        counts = dict.fromkeys(STATES, 0)
        for line in open(path, encoding="utf-8"):
            cells = [c.strip() for c in line.split("|")]
            if len(cells) > 6 and re.match(r"^[A-Z]+-\d+", cells[1]) and cells[5] in counts:
                counts[cells[5]] += 1
        values = list(counts.values())
        rows += sum(values)
        total = [a + b for a, b in zip(total, values)]
        name = re.escape(Path(path).name)
        text = re.sub(
            r"(\(checklist/%s\) \| \d+ \| )\d+ \| \d+ \| \d+ \|" % name,
            lambda m, v=values: m.group(1) + "%d | %d | %d |" % tuple(v),
            text,
        )
    text = re.sub(
        r"\| \*\*\d+\*\* \| \*\*\d+\*\* \| \*\*\d+\*\* \| \*\*\d+\*\* \|",
        "| **%d** | **%d** | **%d** | **%d** |" % (rows, *total),
        text,
        count=1,
    )
    SUMMARY.write_text(text, encoding="utf-8")
    print(total)


if __name__ == "__main__":
    main()
