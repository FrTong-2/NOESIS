"""Verify token counts and bilingual sample parity without executing Markdown."""
from base64 import b64encode
from pathlib import Path
import re

import tiktoken

HERE = Path(__file__).resolve().parent
SHOWCASE = HERE.parents[1] / "showcase"
ENC = tiktoken.get_encoding("o200k_base")
LANGS = ("noesis", "python", "javascript", "rust")


def count(text):
    return len(ENC.encode_ordinary(text))


def check(filename):
    text = (HERE / filename).read_text(encoding="utf-8")
    blocks = re.findall(r"^~~~(\w+)\n(.*?)^~~~$", text, re.M | re.S)
    if [lang for lang, _ in blocks] != list(LANGS) * 6:
        raise ValueError(f"{filename}: unexpected sample order or number")
    rows = []
    for line in text.splitlines():
        if line.startswith("|"):
            cells = [c.strip() for c in line.strip("|").split("|")]
            if cells[-1].isdigit():
                rows.append(cells)
    counts = [count(code) for _, code in blocks]
    functions = [counts[i:i+4] for i in range(0, len(counts), 4)]
    files = sorted(SHOWCASE.glob("*.ns"))
    programs = [[count(p.read_text(encoding="utf-8")),
                 count(b64encode(p.with_suffix(".nsb").read_bytes()).decode("ascii"))]
                for p in files]
    if [row[0] for row in rows[7:-1]] != [p.name for p in files]:
        raise ValueError(f"{filename}: showcase list changed")
    for table in (functions, programs):
        table.append([sum(column) for column in zip(*table)])
    if [list(map(int, row[1:])) for row in rows] != functions + programs:
        raise ValueError(f"{filename}: counts differ from the report")
    print(filename, functions[-1], programs[-1])
    return blocks


if __name__ == "__main__":
    if check("TOKENS.md") != check("TOKENS.zh-CN.md"):
        raise ValueError("The English and Chinese examples differ")
