"""Compare signed decimal streams and validate closed sums, optionally against 0.4."""
from argparse import ArgumentParser
from datetime import datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import platform
import sys
from contextlib import ExitStack
from uuid import uuid4

from .run import HERE, ROOT, SEED, SUFFIX, invoke, workloads
from .sustained import measure, COPIES, ROUNDS


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def main():
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("--previous", type=Path, help="0.4 target/release directory")
    cli.add_argument("--output", default="rerun-check.json")
    args = cli.parse_args()
    output = HERE / args.output
    if output.name != args.output or output.suffix != ".json" or output.exists():
        cli.error("choose an unused .json filename in this directory")
    release = ROOT / "target" / "release"
    tools = {name: release / (name + SUFFIX) for name in ("nsc", "nsbatch", "nsrun")}
    if args.previous:
        tools["previous"] = args.previous.resolve() / ("nsbatch" + SUFFIX)
    compare = HERE / "compare.py"
    files = {**tools, **{p.name: p for p in HERE.glob("*.py")}}
    meta = dict(started_utc=datetime.now(timezone.utc).isoformat(),
                compiler=invoke([tools["nsc"], "--version"])[0].stdout.decode().strip(),
                python=sys.version, system=platform.platform(), processor=platform.processor(),
                sha256={name: digest(path) for name, path in files.items()}, seed=SEED,
                rounds=ROUNDS, warmups=1, timing="Per process with decimal I/O, no compilation. "
                "Rotate Python -S, optional previous nsbatch, current nsbatch. Compare all bytes.",
                cases={}, sums={})
    with ExitStack() as cleanup:
        temp = ROOT / "target" / ("recheck-" + uuid4().hex)
        temp.mkdir()
        cleanup.callback(temp.rmdir)
        for name, program, rows, oracle in workloads():
            if name not in ("signed_mul", "signed_div"):
                continue
            src = HERE / (program + ".ns")
            graph = Path(temp) / (program + ".nsb")
            cleanup.callback(graph.unlink, missing_ok=True)
            invoke([tools["nsc"], "build", src, "-o", graph])
            commands = {"python": [sys.executable, "-S", compare, program]}
            if "previous" in tools:
                commands["previous"] = [tools["previous"], graph]
            commands["nsbatch"] = [tools["nsbatch"], graph]
            case = measure(commands, rows, oracle, COPIES[name])
            case.update(graph_sha256=digest(graph), source_sha256=digest(src))
            meta["cases"][name] = case
            print(name, case["median_ms"], flush=True)
    for name in ("squares", "polynomial"):
        src = ROOT / "showcase" / (name + ".ns")
        stats = meta["sums"][name] = dict(source_sha256=digest(src), rows=[])
        for n in (-1, 0, 1, 2, 1000, 50_000, 100_000, 10**9, 10**30):
            # For consecutive triples use the telescoping quartic identity.
            m = max(0, n)
            value = (m*(m+1)*(2*m+1)//6 if name == "squares"
                     else m*(m+1)*(m+2)*(m+3)//4)
            expected = f"{value}\n".encode()
            cmd = [tools["nsrun"], src, "--input", str(n), "--stats"]
            def steps(flags):
                result = invoke(cmd + flags, expected=expected)[0]
                return json.loads(result.stderr)["steps"]
            row = dict(n=n, value=str(value), steps=steps([]))
            if n <= 50_000 or (n == 100_000 and name == "squares"):
                row["plain_steps"] = steps(["--no-opt"])
            stats["rows"].append(row)
    if any(digest(p) != meta["sha256"][k] for k, p in files.items()):
        raise RuntimeError("inputs changed during measurement")
    with output.open("x", encoding="utf-8", newline="\n") as f:
        json.dump(meta, f, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()
