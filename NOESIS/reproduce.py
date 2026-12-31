"""Rebuild all examples and compare the two independent implementations step for step."""
from collections import Counter
import json
from pathlib import Path
import subprocess
import sys
from noesis.asm import assemble, dump
from noesis.core import encode, decode
from noesis.machine import VM, Rights
from noesis.sdk import read_tokens, token_bytes
from noesis.visual import svg, dot
from noesis.counters import verify_prefixes
from noesis.turing import witness, witness_program

ROOT = Path(__file__).resolve().parent
EX = ROOT / "examples"
RUST = ROOT / "target" / "release" / ("nsrun.exe" if sys.platform == "win32" else "nsrun")


def config():
    return json.loads((EX / "cases.json").read_text("utf8"))


def rust_args(case):
    args = [str(x) for v in case["inputs"] for x in ("--input", v)]
    return args + (["--allow-build"] if case["allow_build"] else [])


def compare(name, case, raw, *, rust):
    g = decode(raw)
    if g != assemble(dump(g)) or encode(g) != raw or read_tokens(token_bytes(g)) != g:
        raise AssertionError(f"round-trip failed on {name}")
    trace = []
    vm = VM(g, case["inputs"], rights=Rights(case["allow_build"]), trace=trace.append)
    output = vm.run()
    if output != case["expected"].encode("utf8"):
        raise AssertionError((name, output, case["expected"]))
    if rust:
        run = subprocess.run([RUST, EX / (name + ".nsb"), "--trace", "--stats", *rust_args(case)],
                             capture_output=True, timeout=15)
        if run.returncode:
            raise RuntimeError(run.stderr.decode("utf8", "replace"))
        *events, stats = map(json.loads, run.stderr.splitlines())
        if events != trace or stats != vm.stats() or run.stdout != output:
            raise AssertionError(f"engine divergence on {name}")
    row = dict(**case, bytes=len(raw), actual=output.decode("utf8"), **vm.stats(),
               initial_nodes=len(g.nodes), rust_trace_match=True if rust else None)
    return row, [t["node"] for t in trace], vm.graph


def main(rust):
    if rust and not RUST.is_file():
        raise SystemExit("Build first with cargo build --release --locked, or pass --reference-only.")
    report, replay = {}, {}
    for name, case in config().items():
        src = (EX / (name + ".nsa")).read_text("utf8")
        g = assemble(src)
        raw = encode(g)
        (EX / (name + ".nsb")).write_bytes(raw)
        row, trail, final_graph = compare(name, case, raw, rust=rust)
        report[name] = row
        replay[name] = dict(**row, trail=trail, source=src, final=dump(final_graph), hex=raw.hex())
        for suffix, text in [(".svg", svg(g, name, Counter(trail))), (".dot", dot(g))]:
            (EX / (name + suffix)).write_text(text, "utf8", newline="\n")
        if final_graph != g:
            (EX / (name + ".published.svg")).write_text(svg(final_graph, name+" / published", Counter(trail)), "utf8", newline="\n")
        print(f"{name:20} {row['steps']:4} steps  {len(raw):4} B  OK")
    proof = verify_prefixes()
    program = witness_program()[2]
    (EX / "tape.nsb").write_bytes(encode(program))
    (EX / "tape.nsa").write_text(dump(program), "utf8", newline="\n")
    data = dict(nsb="1.0", counters=proof, tape=witness(), cases=report)
    (EX / "report.json").write_text(json.dumps(data, ensure_ascii=False, indent=2)+"\n", "utf8", newline="\n")
    template = (ROOT / "docs" / "replay.html.in").read_text("utf8")
    template = template.replace("/*LOGIC*/", (ROOT / "docs" / "replay.js").read_text("utf8"))
    payload = json.dumps(replay, ensure_ascii=False, separators=(",", ":")).replace("<", "\\u003c")
    (EX / "traces.json").write_text(payload+"\n", "utf8", newline="\n")
    (EX / "index.html").write_text(template.replace("/*DATA*/", payload), "utf8", newline="\n")
    print("Transitions checked:", proof["transitions"])


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument("--reference-only", action="store_true")
    main(not parser.parse_args().reference_only)
