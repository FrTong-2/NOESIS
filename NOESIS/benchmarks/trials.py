"""Score independent model trials. Never compile or execute external host-language text."""
import argparse
import base64
from collections import defaultdict
import json
from pathlib import Path
from statistics import mean
from noesis.asm import assemble
from noesis.core import decode
from noesis.machine import VM, Limits, Trap
from noesis.sdk import read_tokens
from .experiment import KINDS, read_graph
from .runtime import ORACLES

LOADERS = {"nsa": lambda data: assemble(data.decode()), "nsb": decode,
           "graph": read_graph, "tokens": read_tokens}
LIMITS = Limits(steps=2000, cells=256, depth=32, output=128, bits=256, builds=0)


def score(item, attempt):
    task, form = item["task"], item["form"]
    if form in LOADERS:
        try:
            if len(attempt["payload_b64"]) > 100_000:
                raise ValueError("oversized response")
            raw = base64.b64decode(attempt["payload_b64"], validate=True)
            g = LOADERS[form](raw)
        except (TypeError, ValueError, RecursionError):
            return False, False
        for x, want in enumerate(ORACLES[task]):
            try:
                vm = VM(g, [x], limits=LIMITS)
                output = vm.run()
                if output or vm.r[1] != want:
                    return True, False
            except Trap:
                return True, False
        return True, True
    # Results for other languages come from an independently isolated grader.
    syntax = attempt["syntax"]
    if type(syntax) is not bool or not attempt.get("grader_id"):
        raise ValueError("external grader evidence required")
    results = attempt["outputs"]
    ok = isinstance(results, list) and all(type(x) is int for x in results)
    return syntax, syntax and ok and results == ORACLES[task]


def summarize(records):
    groups, seen = defaultdict(list), set()
    for row in records:
        key = (row["model"], row["form"], row["task"])
        uid = (*key, row["trial"])
        if uid in seen or key[1] not in KINDS or key[2] not in ORACLES or not row["attempts"]:
            raise ValueError(f"invalid trial {uid}")
        seen.add(uid)
        attempts = row["attempts"]
        counts = [x["completion_tokens"] for x in attempts]
        if not all(type(n) is int and n >= 0 for n in counts):
            raise ValueError("completion_tokens")
        scores = [score(row, a) for a in attempts]
        first_valid, first_ok = scores[0]
        success_at = next((i for i, s in enumerate(scores) if s[1]), None)
        groups[key].append(dict(syntax=first_valid, first=first_ok, solved=success_at is not None,
                                tokens=counts[0], cost=None if first_ok or success_at is None
                                else sum(counts[1:success_at+1])))
    result = []
    for (model, form, task), rows in sorted(groups.items()):
        repairs = [r["cost"] for r in rows if r["cost"] is not None]
        result.append(dict(model=model, form=form, task=task, trials=len(rows),
            syntax_rate=mean(r["syntax"] for r in rows), first_pass=mean(r["first"] for r in rows),
            final_pass=mean(r["solved"] for r in rows), first_tokens=mean(r["tokens"] for r in rows),
            repaired=len(repairs), mean_repair_tokens=mean(repairs) if repairs else None))
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("log", type=Path)
    ns = parser.parse_args()
    with ns.log.open(encoding="utf8") as f:
        print(json.dumps(summarize(json.loads(line) for line in f if line.strip()), indent=2))
