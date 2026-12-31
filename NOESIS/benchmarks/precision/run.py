"""Run from the NOESIS root with python -m benchmarks.precision.run."""
import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
from hashlib import sha256
import json
from math import comb, factorial, prod
import os
from pathlib import Path
import platform
from random import Random
from statistics import median
import subprocess
import sys
from time import perf_counter_ns
from uuid import uuid4


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SUFFIX = ".exe" if os.name == "nt" else ""
SEED = 9142
ROUNDS = 8


def recurrence(n, k):
    """Return U(n), U(n+1) by doubling, for U(n+2) = U(n) + k*U(n+1)."""
    if not n:
        return 0, 1
    a, b = recurrence(n // 2, k)
    c, d = a * (2 * b - k * a), a * a + b * b
    return (d, c + k * d) if n % 2 else (c, d)


def workloads():
    # Match native_timing.main, including the preceding squares RNG draws.
    rng = Random(SEED)
    for _ in range(4096):
        rng.randint(512, 2400)
    small = [(rng.randint(100, 250),) for _ in range(1024)] * 8
    yield "empty", "fibonacci", [], None
    yield "fib_small", "fibonacci", small, lambda n: recurrence(n, 1)[0]
    for name, lo, hi, count, oracle in (
        ("fib_large", 500, 3500, 768, lambda n: recurrence(n, 1)[0]),
        ("pell", 500, 3000, 512, lambda n: recurrence(n, 2)[0]),
        ("factorial", 64, 530, 1536, factorial),
        ("binomial", 256, 1200, 512, lambda n: comb(2 * n, n)),
    ):
        program = "fibonacci" if name == "fib_large" else name
        yield name, program, [(rng.randint(lo, hi),) for _ in range(count)], oracle

    def operand(lo, hi):
        bits = rng.randint(lo, hi)
        return (1 << (bits - 1)) | rng.getrandbits(bits - 1)

    for name, x, y, oracle in (
        ("signed_mul", (1024, 2048), (1024, 2048), lambda a, b: prod((a, b))),
        ("signed_div", (2049, 4096), (256, 1024), lambda a, b: divmod(a, b)[0]),
    ):
        rows = []
        for i in range(2048):
            a, b = operand(*x), operand(*y)
            rows.append((-a if i & 1 else a, -b if i & 2 else b))
        yield name, name, rows, oracle


def invoke(cmd, data=b"", expected=None):
    start = perf_counter_ns()
    result = subprocess.run(cmd, cwd=ROOT, input=data, capture_output=True, timeout=90)
    elapsed = perf_counter_ns() - start
    if result.returncode:
        raise RuntimeError((cmd, result.returncode, result.stderr))
    if expected is not None and result.stdout != expected:
        pos = next((i for i, (a, b) in enumerate(zip(result.stdout, expected)) if a != b),
                   min(len(result.stdout), len(expected)))
        row = 1 + expected[:pos].count(b"\n")
        raise AssertionError(f"{cmd}: wrong output at byte {pos}, row {row}")
    return result, elapsed


def build(program, nsc, directory, cleanup):
    source = (ROOT / "readable" if program == "fibonacci" else HERE) / (program + ".ns")
    graph = directory / (program + ".nsb")
    exe = directory / (program + SUFFIX)
    cleanup.callback(graph.unlink, missing_ok=True)
    cleanup.callback(exe.unlink, missing_ok=True)
    _, graph_ns = invoke([nsc, "build", source, "-o", graph])
    _, native_ns = invoke([nsc, "native", source, "-o", exe])
    details = dict(source=source.relative_to(ROOT).as_posix(),
                   source_sha256=sha256(source.read_bytes()).hexdigest(),
                   graph_sha256=sha256(graph.read_bytes()).hexdigest(),
                   graph_build_ns=graph_ns, native_build_ns=native_ns, exe_bytes=exe.stat().st_size)
    return graph, exe, details


def measure(commands, rows, oracle):
    data = "".join(" ".join(map(str, row)) + "\n" for row in rows).encode("ascii")
    answers = [oracle(*row) for row in rows]
    bits = [abs(x).bit_length() for x in answers]
    if bits and (min(bits) <= 64 or max(bits) > 4096):
        raise AssertionError("unexpected output width")
    expected = "".join(f"{x}\n" for x in answers).encode("ascii")
    stats = {}
    for key in ("nsbatch", "slow"):
        p, _ = invoke([*commands[key], "--stats"], data, expected)
        counts = stats[key] = json.loads(p.stderr)
        if (counts["rows"] != len(rows) or counts["fast"] != 0
                or counts["full"] + counts.get("wide", 0) != len(rows)
                or (key == "slow" and counts["full"] != len(rows))):
            raise AssertionError((key, counts))
    order = list(commands)
    samples = {key: [] for key in order}
    for key in order:
        invoke(commands[key], data, expected)
    for _ in range(ROUNDS):
        for key in order:
            _, ns = invoke(commands[key], data, expected)
            samples[key].append(ns)
        order = order[1:] + order[:1]
    times = {key: round(median(values) / 1e6, 5) for key, values in samples.items()}
    return dict(rows=len(rows), input_bytes=len(data), output_bytes=len(expected),
                input_sha256=sha256(data).hexdigest(), output_sha256=sha256(expected).hexdigest(),
                output_bits=[min(bits), max(bits)] if bits else [], stats=stats,
                median_ms=times, samples_ns=samples)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release", type=Path, default=ROOT / "target" / "release")
    parser.add_argument("--output", default="rerun.json", help="unused .json filename in this folder")
    args = parser.parse_args()
    output = HERE / args.output
    if output.name != args.output or output.suffix != ".json" or output.exists():
        parser.error("choose an unused .json filename, without a directory")
    release = args.release.resolve()
    nsc, batch = (release / (name + SUFFIX) for name in ("nsc", "nsbatch"))
    compare = HERE / "compare.py"
    report = dict(
        started_utc=datetime.now(timezone.utc).isoformat(), python=sys.version,
        implementation=platform.python_implementation(), system=platform.platform(),
        processor=platform.processor(), rustc=invoke(["rustc", "--version"])[0].stdout.decode().strip(),
        compiler=invoke([nsc, "--version"])[0].stdout.decode().strip(),
        files_sha256={p.name: sha256(p.read_bytes()).hexdigest() for p in
                      (nsc, batch, release / "libnoesis_nvm.rlib", compare, Path(__file__))},
        seed=SEED, rounds=ROUNDS, warmups=1,
        order="python, nsbatch, slow, aot. Rotate left by one after each measured round.",
        builds={}, cases={},
    )
    with ExitStack() as cleanup:
        # Inherit the workspace ACL on Windows, including sandbox access.
        temp = HERE / ("precision-" + uuid4().hex)
        temp.mkdir()
        cleanup.callback(temp.rmdir)
        programs = {}
        for name, program, rows, oracle in workloads():
            if program not in programs:
                graph, exe, details = build(program, nsc, temp, cleanup)
                programs[program] = graph, exe
                report["builds"][program] = details
            graph, exe = programs[program]
            commands = {
                "python": [sys.executable, compare, program],
                "nsbatch": [batch, graph],
                "slow": [batch, graph, "--slow"],
                "aot": [exe, "--batch"],
            }
            case = report["cases"][name] = measure(commands, rows, oracle)
            print(name, case["median_ms"], case["stats"]["nsbatch"], flush=True)
    with output.open("x", encoding="utf8", newline="\n") as f:
        json.dump(report, f, indent=2, ensure_ascii=False)
        f.write("\n")


if __name__ == "__main__":
    main()
