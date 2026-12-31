"""Longer decimal streams. Run with py -m benchmarks.precision.sustained."""
import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import platform
from statistics import median
import sys
from uuid import uuid4

from .run import HERE, ROOT, SEED, SUFFIX, invoke, workloads


ROUNDS = 6  # Balance all positions for both two-way and three-way comparisons.
COPIES = dict(empty=1, fib_small=8, fib_large=4, pell=4, factorial=8, binomial=4,
              signed_mul=8, signed_div=8)
MATH = """\
import math, sys
sys.stdout.reconfigure(encoding="ascii", newline="\\n")
if sys.argv[1] == "factorial":
    for line in sys.stdin.buffer:
        print(math.factorial(int(line)))
else:
    for line in sys.stdin.buffer:
        n = int(line)
        print(math.comb(2*n, n))
"""


def measure(commands, rows, oracle, copies):
    # Repeat only the input and reference bytes. Each child recomputes every row.
    data = "".join(" ".join(map(str, row)) + "\n" for row in rows).encode("ascii") * copies
    expected = "".join(f"{oracle(*row)}\n" for row in rows).encode("ascii") * copies
    order = list(commands)
    samples = {key: [] for key in order}
    for key in order:
        invoke(commands[key], data, expected)
    for _ in range(ROUNDS):
        for key in order:
            _, ns = invoke(commands[key], data, expected)
            samples[key].append(ns)
        order = order[1:] + order[:1]
    return dict(copies=copies, rows=len(rows) * copies, input_bytes=len(data),
                output_bytes=len(expected), input_sha256=sha256(data).hexdigest(),
                output_sha256=sha256(expected).hexdigest(),
                median_ms={k: median(v) / 1e6 for k, v in samples.items()}, samples_ns=samples)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", default="sustained-rerun.json")
    args = parser.parse_args()
    output = HERE / args.output
    if output.name != args.output or output.suffix != ".json" or output.exists():
        parser.error("choose an unused .json filename in this directory")
    nsc, batch = (ROOT / "target" / "release" / (name + SUFFIX) for name in ("nsc", "nsbatch"))
    compare = HERE / "compare.py"
    files = (nsc, batch, compare, HERE / "run.py", Path(__file__))
    report = dict(
        started_utc=datetime.now(timezone.utc).isoformat(), python=sys.version,
        implementation=platform.python_implementation(), system=platform.platform(),
        processor=platform.processor(), compiler=invoke([nsc, "--version"])[0].stdout.decode().strip(),
        files_sha256={p.name: sha256(p.read_bytes()).hexdigest() for p in files},
        seed=SEED, rounds=ROUNDS, warmups=1, python_flags=["-S"],
        order="python, nsbatch, optional python_math. Rotate left after each measured round.",
        timing="Fresh process per sample, including startup, decimal I/O and exit. No subtraction.",
        validation="Every warmup and sample checked byte for byte against repeated reference output.",
        builds={}, cases={},
    )
    with ExitStack() as cleanup:
        temp = HERE / ("sustained-" + uuid4().hex)
        temp.mkdir()
        cleanup.callback(temp.rmdir)
        for name, program, rows, oracle in workloads():
            graph = temp / (program + ".nsb")
            if program not in report["builds"]:
                source = (ROOT / "readable" if program == "fibonacci" else HERE) / (program + ".ns")
                cleanup.callback(graph.unlink, missing_ok=True)
                invoke([nsc, "build", source, "-o", graph])
                report["builds"][program] = dict(source=source.relative_to(ROOT).as_posix(),
                    source_sha256=sha256(source.read_bytes()).hexdigest(),
                    graph_sha256=sha256(graph.read_bytes()).hexdigest())
            commands = {"python": [sys.executable, "-S", compare, program], "nsbatch": [batch, graph]}
            if program in ("factorial", "binomial"):
                commands["python_math"] = [sys.executable, "-S", "-c", MATH, program]
            case = report["cases"][name] = measure(commands, rows, oracle, COPIES[name])
            print(name, case["rows"], case["median_ms"], flush=True)
    if any(report["files_sha256"][p.name] != sha256(p.read_bytes()).hexdigest() for p in files):
        raise RuntimeError("benchmark binary or script changed during measurement")
    with output.open("x", encoding="utf8", newline="\n") as f:
        json.dump(report, f, indent=2, ensure_ascii=False)
        f.write("\n")


if __name__ == "__main__":
    main()
