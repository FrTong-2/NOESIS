"""Run from NOESIS after cargo build --locked --release --lib --bins."""
from datetime import datetime, timezone
import json
from math import comb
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
EXT = ".exe" if os.name == "nt" else ""
NSC = ROOT / "target" / "release" / ("nsc" + EXT)


def call(cmd, data=b""):
    start = perf_counter_ns()
    result = subprocess.run(cmd, input=data, capture_output=True, check=True, timeout=60)
    return result.stdout, (perf_counter_ns() - start) / 1e6


def main():
    work = ROOT / "target" / ("cross-" + uuid4().hex[:10])
    work.mkdir()
    rust = work / ("cases" + EXT)
    subprocess.run(["rustc", "--edition", "2021", "-O", HERE / "cases.rs", "-o", rust], check=True)
    subprocess.run(["rustc", "--edition", "2021", "-O", "--emit", "asm",
                    HERE / "cases.rs", "-o", work / "cases.s"], check=True)
    for name in ("polynomial", "fib"):
        call([NSC, "native", ROOT / "showcase" / (name+".ns"), "-o", work / (name+EXT)])
    plain = work / ("plain" + EXT)
    call([NSC, "native", ROOT / "showcase/polynomial.ns", "--no-opt", "-o", plain])
    rng = Random(504)
    fib = [0, 1]
    for _ in range(75):
        fib.append(sum(fib[-2:]))
    assert max(fib[-1], 24*comb(9503, 4)) < 2**53
    report = dict(utc=datetime.now(timezone.utc).isoformat(), system=platform.platform(),
                  cpu=platform.processor(), python=sys.version, seed=504, rounds=5,
                  versions={str(tool).split(os.sep)[-1]: call([tool, "--version"])[0].decode().strip()
                            for tool in ("rustc", "node", NSC)}, cases={})
    for case, count in [("empty", 0), ("polynomial", 512), ("formula_small", 512),
                        ("formula", 100000), ("fib", 100000)]:
        mode = {"empty": "polynomial", "formula_small": "formula"}.get(case, case)
        native = "fib" if mode == "fib" else "polynomial"
        bounds = (55, 75) if mode == "fib" else (7000, 9500)
        if case == "formula_small":
            values = same_inputs
        else:
            values = [rng.randint(*bounds) for _ in range(count)]
        if case == "polynomial":
            same_inputs = values
        expected = [fib[n] if mode == "fib" else 6*comb(n+3, 4) for n in values]
        def stream(rows):
            return "".join(f"{i}\n" for i in rows).encode("ascii")
        data, oracle = stream(values), stream(expected)
        commands = dict(noesis=[work / (native+EXT), "--batch"], rust=[rust, mode],
                        python=[sys.executable, "-S", HERE / "cases.py", mode],
                        node=["node", HERE / "cases.cjs", mode])
        if case == "polynomial":
            commands["noesis_plain"] = [plain, "--batch"]
        samples = {k: [] for k in commands}
        order = list(commands)
        for r in range(6):
            for name in order:
                out, ms = call(commands[name], data)
                if out != oracle:
                    raise ValueError((case, name, "output differs"))
                if r:
                    samples[name].append(ms)
            order = order[1:] + order[:1]
        times = {k: round(median(v), 3) for k, v in samples.items()}
        report["cases"][case] = dict(rows=count, bounds=bounds, median_ms=times, samples_ms=samples)
        print(case, times, flush=True)
    (work / "results.json").write_text(json.dumps(report, indent=2)+"\n", encoding="utf8")
    print(work)


if __name__ == "__main__":
    main()
