"""Time Windows/Linux command paths. Run after cargo build --release --lib --bins.

Only the legacy source entry and Python comparators launch a Python child. All
0.3 compilation and execution below go through native executables. Fresh process
times include startup, file reads, pipes and exit, with OS caches left intact.
"""
from contextlib import contextmanager
import json
from pathlib import Path
import platform
from random import Random
from statistics import median
import subprocess
import sys
from time import perf_counter_ns
from uuid import uuid4

from .command_timing import ROOT, RUST, run_case, fib_pair


NSC = RUST.with_name("nsc" + RUST.suffix)
BATCH = RUST.with_name("nsbatch" + RUST.suffix)
PYTHON = [sys.executable, "benchmarks/cli_squares.py"]
SQUARES = Path("readable/energy.ns")
FIB = Path("readable/fibonacci.ns")
SEED = 9142


def invoke(*args, stdin=b""):
    result = subprocess.run(args, cwd=ROOT, input=stdin, capture_output=True, timeout=90)
    if result.returncode:
        raise RuntimeError((args, result.returncode, result.stderr))
    return result


@contextmanager
def temporary_outputs():
    directory = ROOT / ".bench-build" / ("native-" + uuid4().hex)
    directory.mkdir(parents=True)
    generated = []
    try:
        yield directory, generated
    finally:
        for path in generated:
            path.unlink(missing_ok=True)
        directory.rmdir()


def compile_samples(directory, generated):
    # Check each reference binary with the current compiler before timing it.
    samples, sizes, binaries = {}, {}, {}
    for src in (SQUARES, FIB):
        target = directory / src.with_suffix(".nsb").name
        invoke(NSC, "build", src, "-o", target)
        generated.append(target)
        if target.read_bytes() != (ROOT / src.with_suffix(".nsb")).read_bytes():
            raise RuntimeError(f"Stale reference binary for {src}")
        samples[src] = []
    # Include the first link and rotate the build order. Validate every new exe.
    order = [SQUARES, FIB]
    for i in range(4):
        for src in order:
            exe = directory / f"{src.stem}-{i}{RUST.suffix}"
            start = perf_counter_ns()
            invoke(NSC, "native", src, "-o", exe)
            samples[src].append(perf_counter_ns() - start)
            generated.append(exe)
            if int(invoke(exe, "--input", "10").stdout) != (385 if src == SQUARES else 55):
                raise AssertionError(f"Bad result from {src}")
            sizes[src] = exe.stat().st_size
            binaries[src] = exe
        order.reverse()
    timing = {src.stem: dict(samples_ns=times, median_ms=round(median(times)/1e6, 4),
                             min_ms=round(min(times)/1e6, 4), max_ms=round(max(times)/1e6, 4),
                             executable_bytes=sizes[src])
              for src, times in samples.items()}
    return binaries, timing


def stream(values):
    return "".join(f"{v}\n" for v in values).encode("ascii")


def batch_times(src, exe, rows):
    data = stream(rows)
    fib = src == FIB
    stats = json.loads(invoke(BATCH, src, "--stats", stdin=data).stderr)
    if (stats["full"] + stats.get("wide", 0) if fib else stats["fast"]) != len(rows):
        raise AssertionError(stats)
    cases = {
        "python": [*PYTHON, "fib"] if fib else PYTHON,
        "source": [BATCH, src],
        "nsb": [BATCH, src.with_suffix(".nsb")],
        "aot": [exe, "--batch"],
    }
    options = {"oracle": lambda n: fib_pair(n)[0]} if fib else {}
    return run_case(cases, rows, data, rounds=8, **options), stats


def main():
    n = 2048
    rng = Random(SEED)
    rows = [rng.randint(512, 2400) for _ in range(4096)]
    wide = [rng.randint(100, 250) for _ in range(1024)] * 8
    with temporary_outputs() as (directory, generated):
        exe, build = compile_samples(directory, generated)
        single = run_case({
            "python": [*PYTHON, str(n)],
            "legacy_frontend": [sys.executable, "-m", "noesis", "nsrun", SQUARES,
                                "--native", "--input", str(n)],
            "source": [RUST, SQUARES, "--input", str(n)],
            "nsb": [RUST, SQUARES.with_suffix(".nsb"), "--input", str(n)],
            "aot": [exe[SQUARES], "--input", str(n)],
        }, [n], b"", rounds=10)
        batch, batch_stats = batch_times(SQUARES, exe[SQUARES], rows)
        bigint, bigint_stats = batch_times(FIB, exe[FIB], wide)
    for name, times in (("build", build), ("single", single), ("batch", batch), ("bigint", bigint)):
        print(name, {k: r["median_ms"] for k, r in times.items()})
    report = dict(
        python=sys.version, system=platform.platform(), processor=platform.processor(),
        rustc=invoke("rustc", "--version").stdout.decode().strip(),
        compiler=invoke(NSC, "--version").stdout.decode().strip(), profile="release",
        seed=SEED, single_n=n, batch_rows=len(rows), bigint_rows=len(wide),
        warmups_per_run_case=1, build_warmups=0,
        schedule="Rotate command order by one each round. Every run launches a fresh process.",
        legacy_frontend="0.2 Python source compiler with current Rust execution engine",
        batch_stats=batch_stats, bigint_stats=bigint_stats, build=build,
        single=single, batch=batch, bigint=bigint,
    )
    Path(__file__).with_name("native_results.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False)+"\n", "utf8", newline="\n")


if __name__ == "__main__":
    main()
