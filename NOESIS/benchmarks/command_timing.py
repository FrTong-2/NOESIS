"""Fresh processes, measured from parent. All disk I/O, startup and piping included."""
import json
import platform
from pathlib import Path
from random import Random
from statistics import median
import subprocess
import sys
from time import perf_counter_ns

from noesis import encode
from noesis.semantic import load_source
from reproduce import ROOT, RUST


def run_case(commands, values, stdin, rounds=9, oracle=lambda n: n*(n+1)*(2*n+1)//6):
    # Closed forms and recurrences here are only used as independent answer checks.
    expected = [oracle(n) for n in values]
    samples = {key: [] for key in commands}
    order = list(commands)
    for r in range(-1, rounds):
        for key in order:
            t0 = perf_counter_ns()
            p = subprocess.run(commands[key], cwd=ROOT, capture_output=True, input=stdin, timeout=45)
            elapsed = perf_counter_ns() - t0
            if p.returncode or [int(x) for x in p.stdout.splitlines()] != expected:
                raise AssertionError((key, p.returncode, p.stderr))
            if r >= 0:
                samples[key].append(elapsed)
        order = order[1:] + order[:1]
    return {key: dict(samples_ns=times, median_ms=round(median(times)/1e6, 4))
            for key, times in samples.items()}


def fib_pair(n):
    if n == 0:
        return 0, 1
    a, b = fib_pair(n // 2)
    c, d = a * (2*b - a), a*a + b*b
    return (d, c+d) if n % 2 else (c, d)


def main():
    src = Path("readable/energy.ns")
    binary = src.with_suffix(".nsb")
    if encode(load_source(ROOT/src).graph) != (ROOT/binary).read_bytes():
        raise RuntimeError("Rebuild examples using build_readable.py")
    python = [sys.executable, "benchmarks/cli_squares.py"]
    n = 2048
    single = run_case({"python": [*python, str(n)], "nsb": [RUST, binary, "--input", str(n)],
                       "ns": [sys.executable, "-m", "noesis", "nsrun", src, "--native", "--input", str(n)]},
                      [n], b"")
    rng = Random(9142)
    rows = [rng.randint(512, 2400) for _ in range(4096)]
    raw = "".join(f"{v}\n" for v in rows).encode()
    batch = run_case({"python": python, "nsbatch": [RUST.with_name("nsbatch"+RUST.suffix), binary]},
                     rows, raw, rounds=6)
    # Measure real fallback cost, including discarded speculative work.
    fib = Path("readable/fibonacci.nsb")
    if encode(load_source(ROOT/fib.with_suffix(".ns")).graph) != (ROOT/fib).read_bytes():
        raise RuntimeError("Rebuild examples using build_readable.py")
    wide = [rng.randint(100, 250) for _ in range(1024)]
    stream = "".join(f"{v}\n" for v in wide).encode()
    batch_fib = [RUST.with_name("nsbatch"+RUST.suffix), fib]
    check = subprocess.run([*batch_fib, "--stats"], cwd=ROOT, capture_output=True, input=stream,
                           timeout=45, check=True)
    stats = json.loads(check.stderr)
    if stats["full"] + stats.get("wide", 0) != len(wide):
        raise AssertionError("expected every row to fall back")
    wide_commands = {"python": [*python, "fib"], "nsbatch": batch_fib,
                     "nsbatch_slow": [*batch_fib, "--slow"]}
    bigint = run_case(wide_commands, wide, stream, rounds=6, oracle=lambda n: fib_pair(n)[0])
    # Repeating the same input distribution amortizes process startup.
    repeats = 8
    sustained = run_case(wide_commands, wide*repeats, stream*repeats, rounds=6,
                         oracle=lambda n: fib_pair(n)[0])
    results = dict(python=sys.version, system=platform.platform(), single_n=n, batch_rows=len(rows),
                   seed=9142, single=single, batch=batch, bigint_rows=len(wide), bigint=bigint,
                   sustained_rows=len(wide)*repeats, sustained=sustained)
    for label, tests in (("single", single), ("batch", batch), ("bigint", bigint),
                         ("sustained", sustained)):
        print(label, {k: r["median_ms"] for k, r in tests.items()})
    Path(__file__).with_name("command_results.json").write_text(
        json.dumps(results, ensure_ascii=False, indent=2)+"\n", "utf8", newline="\n")


if __name__ == "__main__":
    main()
