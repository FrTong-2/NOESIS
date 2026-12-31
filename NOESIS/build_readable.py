"""Build the readable corpus and check it independently on each NVM path."""
import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess

from noesis import encode, decode
from noesis.asm import assemble, dump
from noesis.bundle import pack, unpack
from noesis.machine import VM
from noesis.semantic import compile_source, load_source, explain
from reproduce import ROOT, RUST

DIR = ROOT / "readable"


def cases():
    return json.loads((DIR / "cases.json").read_text("utf8"))


def check_rust(path, inputs, output, stats, trail):
    args = [str(arg) for v in inputs for arg in ("--input", v)]
    for flags in [[], ["--slow"], ["--trace"]]:
        p = subprocess.run([RUST, path, "--stats", *flags, *args], capture_output=True, timeout=10)
        if p.returncode or p.stdout != output:
            raise AssertionError((path, flags, p.stdout, p.stderr))
        *events, info = map(json.loads, p.stderr.splitlines())
        if info != stats or events != (trail if flags == ["--trace"] else []):
            raise AssertionError(f"Rust divergence: {path} {flags}")


def build(name, spec, rust=True):
    title, summary, inputs, expected = spec
    raw = (DIR / (name + ".ns")).read_bytes()
    unit = compile_source(raw)
    original = compile_source(raw, optimize=False)
    graph = unit.graph
    binary = encode(graph)
    archive = pack(raw, graph)
    if unpack(archive) != (raw, graph) or decode(binary) != graph or assemble(explain(unit)) != graph:
        raise AssertionError(f"Round-trip failure: {name}")
    trail = []
    vm = VM(graph, inputs, trace=trail.append)
    output = vm.run()
    naive = VM(original.graph, inputs)
    wanted = "".join(f"{v}\n" for v in expected).encode()
    if not (naive.run() == output == wanted and naive.cursor == vm.cursor == len(inputs)):
        raise AssertionError((name, output, wanted))
    target = DIR / (name + ".nsb")
    package = DIR / (name + ".nsp")
    target.write_bytes(binary)
    package.write_bytes(archive)
    if load_source(package) != unit:
        raise AssertionError(f"Package/compiler mismatch: {name}")
    if rust:
        check_rust(target, inputs, output, vm.stats(), trail)
    visits = Counter(t["node"] for t in trail)
    nodes = [dict(id=i, text=line, line=unit.origins[i].line, visits=visits[i])
             for i, line in enumerate(dump(graph).splitlines()[1:])]
    report = dict(title=title, source_bytes=len(raw), nsb_bytes=len(binary), nsp_bytes=len(archive),
                  unoptimized_steps=naive.steps, **vm.stats(), inputs=inputs, expected=expected,
                  output=output.decode(), outputs=unit.outputs, register_peak=unit.peak_registers,
                  shared=unit.shared, simplified=unit.simplified, rust_checked=True if rust else None)
    display = dict(id=name, title=title, summary=summary, source=raw.decode(), output=output.decode(),
                   inputs=list(map(str, inputs)), steps=vm.steps, bytes=len(binary), nodes=nodes)
    return report, display


def main(rust):
    if rust and not RUST.is_file():
        raise SystemExit("Run cargo build --release --locked or add --reference-only.")
    report, cases_ui = {}, []
    book = ["NOESIS 0.2    可读程序示例", "每个 .ns 文件都能单独修改和执行。按 Ctrl+F 查找算法或名称。"]
    for key, spec in cases().items():
        record, case = build(key, spec, rust)
        report[key] = record
        cases_ui.append(case)
        print(f"{key:<12} {record['source_bytes']:3} B source, {record['nodes']:3} nodes, "
              f"{record['unoptimized_steps']:3} -> {record['steps']:3} steps  OK")
        book.extend(["", f"【{key}.ns】 {case['title']}", case["summary"], "", case["source"].rstrip(),
                     "", "输入  " + (" ".join(case["inputs"]) or "无"),
                     "输出  " + "  ".join(case["output"].splitlines()), "─"*48])
    template = (ROOT / "docs" / "semantics.html.in").read_text("utf8")
    payload = json.dumps(cases_ui, ensure_ascii=False, separators=(",", ":")).replace("<", "\\u003c")
    (DIR/"index.html").write_text(template.replace("/*CASES*/", payload), "utf8", newline="\n")
    (DIR/"report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2)+"\n", "utf8", newline="\n")
    (DIR/"可读程序.txt").write_text("\n".join(book)+"\n", "utf-8-sig", newline="\r\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--reference-only", action="store_true")
    main(not p.parse_args().reference_only)
