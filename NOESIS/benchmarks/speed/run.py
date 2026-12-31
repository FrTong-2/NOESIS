"""Run with python -m benchmarks.speed.run from the NOESIS directory."""
import argparse
from contextlib import contextmanager, nullcontext
from itertools import permutations
import json
import os
from pathlib import Path
import platform
from random import Random
from statistics import median
import subprocess
import sys
from time import perf_counter_ns

from noesis import Op, encode
from noesis.machine import VM
from noesis.semantic import compile_source
from . import tasks

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SEED = 91037


def workloads():
    rng = Random(SEED)
    short = [(n,) for n in range(32)]
    long = [(512 + 61*n,) for n in range(32)]
    rng.shuffle(short)
    rng.shuffle(long)
    # Task id, reviewed comparator, one exact input cycle, normal and BigInt cycle counts.
    yield "affine", tasks.affine, [(rng.randint(-10000, 10000),) for _ in range(32)], 7000, 250
    yield "series_short", tasks.series, short, 2000, 32
    yield "series_long", tasks.series, long, 32, 1
    yield "squares", tasks.squares, long, 8, 1
    yield "fib", tasks.fib, [(n,) for n in [0, 1] + list(range(3, 91, 3))], 320, 10
    yield "dot", tasks.dot, [tuple(rng.randint(-100, 100) for _ in range(8)) for _ in range(32)], 3500, 100
    orders = [tuple(rng.randint(1, 18) for _ in range(3)) +
              tuple(rng.randint(0, 5) for _ in range(3)) for _ in range(32)]
    yield "order", tasks.order, orders, 3500, 100


def build():
    command = ["cargo", "build", "--locked", "--offline", "--release", "--example", "ns_speed"]
    subprocess.run(command, check=True, cwd=ROOT)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not target.is_absolute():
        target = ROOT / target
    return target / "release" / "examples" / ("ns_speed.exe" if os.name == "nt" else "ns_speed")


@contextmanager
def worker(executable, binary, dst, inputs, answers):
    with subprocess.Popen([executable], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          encoding="ascii", text=True) as p:
        try:
            print(dst, binary.hex(), file=p.stdin)
            for args, expected in zip(inputs, answers, strict=True):
                print(expected, *args, file=p.stdin)
            print(file=p.stdin, flush=True)
            if p.stdout.readline().strip() != "ready":
                raise RuntimeError("NVM preflight failed")
            yield p
        finally:
            p.stdin.close()
            if p.wait(timeout=10):
                raise RuntimeError("NVM benchmark worker failed")


def checksum(answers):
    return sum(i * value for i, value in enumerate(answers, 1)) % (1 << 64)


def timed_python(fn, columns):
    start = perf_counter_ns()
    result = list(map(fn, *columns))
    return perf_counter_ns() - start, result


def measure(name, fn, rows, repeats, big_repeats, runner, rounds):
    source = (HERE / (fn.__name__ + ".ns")).read_bytes()
    program = compile_source(source)
    graph = program.graph
    binary = encode(graph)
    # All fixtures finish with one OUT followed by HALT. The OUT source register
    # is still readable after the wide machine stops, avoiding decimal parsing.
    _, shape, output_ids = program.outputs[-1]
    if len(program.outputs) != 1 or shape != () or len(output_ids) != 1:
        raise ValueError("Expected a single scalar result")
    op, dst, successor = graph.nodes[output_ids[0]]
    if op != Op.OUT or graph.nodes[successor] != (Op.HALT,):
        raise ValueError("Expected final OUT -> HALT")

    truth = [fn(*row) for row in rows]
    steps = []
    for args, answer in zip(rows, truth, strict=True):
        reference = VM(graph, args)
        if reference.run() != f"{answer}\n".encode() or reference.cursor != len(args):
            raise AssertionError((name, args, answer, reference.state()))
        steps.append(reference.steps)

    columns = tuple(col * repeats for col in zip(*rows))
    expected = truth * repeats
    engines = ("python", "fast", "bigint") if runner else ("python",)
    schedule = list(permutations(engines))
    stats = {}
    for engine in engines:
        cycles = big_repeats if engine == "bigint" else repeats
        stats[engine] = dict(batch_calls=cycles*len(rows), checksum=checksum(truth*cycles), elapsed_ns=[])

    context = worker(runner, binary, dst, rows, truth) if runner else nullcontext()
    with context as child:
        for i in range(-1, rounds):
            for engine in schedule[i % len(schedule)]:
                record = stats[engine]
                if engine == "python":
                    elapsed, observed = timed_python(fn, columns)
                    if observed != expected or checksum(observed) != record["checksum"]:
                        raise AssertionError("CPython batch mismatch")
                    del observed
                else:
                    cycles = record["batch_calls"] // len(rows)
                    print(engine, cycles, file=child.stdin, flush=True)
                    elapsed, count, actual = map(int, child.stdout.readline().split())
                    if (count, actual) != (record["batch_calls"], record["checksum"]):
                        raise AssertionError(f"{engine} checksum mismatch")
                if i >= 0:
                    record["elapsed_ns"].append(elapsed)
    for record in stats.values():
        record["median_ns"] = round(median(record["elapsed_ns"])/record["batch_calls"], 3)
    result = dict(function=fn.__name__, nsb_bytes=len(binary), nodes=len(graph.nodes), inputs=rows,
                  expected=truth, steps=steps, measurements=stats)
    if runner:
        result["python_over_fast"] = round(stats["python"]["median_ns"]/stats["fast"]["median_ns"], 3)
    print(f"{name:14}", " ".join(f"{k} {v['median_ns']:9.2f} ns" for k,v in stats.items()),
          f"ratio {result.get('python_over_fast', '-')}", flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--python-only", action="store_true", help="Check CPython against the VM without Rust or a results file")
    parser.add_argument("--rounds", type=int, default=6)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("expected positive rounds")
    runner = None if args.python_only else build()
    results = {name: measure(name, fn, rows, n, m, runner, args.rounds)
               for name, fn, rows, n, m in workloads()}
    if runner is not None:
        data = dict(python=sys.version, platform=platform.platform(), processor=platform.processor(),
                    rustc=subprocess.check_output(["rustc", "--version"], text=True).strip(),
                    profile="release", seed=SEED, rounds=args.rounds, warmup_batches=1,
                    schedule_cycle=list(permutations(("python", "fast", "bigint"))), cases=results)
        (HERE / "results.json").write_text(json.dumps(data, ensure_ascii=False, indent=2)+"\n",
                                           encoding="utf8", newline="\n")


if __name__ == "__main__":
    main()
