"""Reproduce seven encodings of three finite, equivalent integer-function tasks."""
import base64
import importlib.metadata
import json
import os
import platform
from pathlib import Path
from random import Random
import statistics
import sys
import timeit
from noesis.asm import assemble, dump
from noesis.core import Graph, Invalid, Op, SIG, decode, encode
from noesis.sdk import Draft, apply_delta, delta, read_tokens, token_bytes
from .runtime import CORPUS, ROOT, ORACLES, build_c, measure

HERE = Path(__file__).parent
LOCAL_CACHE = ROOT / ".tools" / "tokens"
if LOCAL_CACHE.exists():
    os.environ.setdefault("TIKTOKEN_CACHE_DIR", str(LOCAL_CACHE))
KINDS = ("python", "c", "wasm", "nsa", "nsb", "graph", "tokens")


def graph_bytes(g):
    return json.dumps([g.entry, [[i,*row] for i,row in sorted(g.nodes.items())]],
                      separators=(",", ":")).encode()


def read_graph(raw):
    entry, rows = json.loads(raw)
    table = {i: tuple(row) for i, *row in rows}
    if len(rows) != len(table):
        raise Invalid("duplicate graph ID")
    return Graph(entry, table)


def micro(fn):
    return round(statistics.median(timeit.repeat(fn, number=200, repeat=5))*1e9/200, 2)


def changes(a, b):
    """Levenshtein edit distance, not the size of a transport patch."""
    line = list(range(len(b)+1))
    for i, x in enumerate(a, 1):
        column = [i]
        for j, y in enumerate(b, 1):
            column.append(min(line[j]+1, column[-1]+1, line[j-1]+int(x != y)))
        line = column
    return line[-1]


def measure_encoding(raw, edited, binary, tokenizer):
    transport = base64.b64encode(raw) if binary else raw
    modified = base64.b64encode(edited) if binary else edited
    bpe = edits = None
    if tokenizer is not None:
        pieces = tokenizer.encode(transport.decode("utf8"))
        bpe = len(pieces)
        edits = changes(pieces, tokenizer.encode(modified.decode("utf8")))
    return dict(bytes=len(raw), channel="base64" if binary else "utf8",
                transmitted_bytes=len(transport), o200k_base=bpe, edit_bytes=changes(raw, edited),
                edit_bpe=edits, cases_per_kib=round(21*1024/len(raw), 2))


def corpus(name, tokenizer, wasm):
    def source(ext):
        return (CORPUS / f"{name}.{ext}").read_text("utf8").strip()+"\n"
    g = assemble(source("nsa"))
    matches = {i: (op, reg, 4, end) for i, (op, *args) in g.nodes.items()
               if op == Op.CONST for reg, n, end in [args] if n == 3}
    if len(matches) != 1:
        raise AssertionError("expected one edit site")
    changed = g.edit(matches)
    patch = delta(g, changed)
    if apply_delta(g, patch) != changed:
        raise AssertionError("patch")
    rows = {}
    for ext, kind in [("py","python"), ("c","c")]:
        s = source(ext)
        rows[kind] = measure_encoding(s.encode(), s.replace("+ 3", "+ 4").encode(), False, tokenizer)
        rows[kind]["serialize_ns"] = micro(s.encode)
    if wasm is not None:
        wat = source("wat")
        raw = bytes(wasm.wat2wasm(wat))
        modified = bytes(wasm.wat2wasm(wat.replace("i32.const 3", "i32.const 4")))
        (CORPUS / f"{name}.wasm").write_bytes(raw)
        rows["wasm"] = measure_encoding(raw, modified, True, tokenizer)
        rows["wasm"]["wat_to_wasm_ns"] = micro(lambda: wasm.wat2wasm(wat))
        rows["wasm"]["serialize_ns"] = None
    else:
        rows["wasm"] = None
    for kind, ext, writer, reader, binary in [
        ("nsa", "nsa", lambda g: dump(g).encode(), lambda raw: assemble(raw.decode()), False),
        ("nsb", "nsb", encode, decode, True),
        ("graph", "json", graph_bytes, read_graph, False),
        ("tokens", "nst", token_bytes, read_tokens, True),
    ]:
        raw = writer(g)
        if reader(raw) != g or reader(writer(changed)) != changed:
            raise AssertionError("graph mismatch")
        if kind != "nsa":
            (CORPUS / f"{name}.{ext}").write_bytes(raw)
        elif source(ext).encode() != raw:
            raise AssertionError("noncanonical debug view")
        row = rows[kind] = measure_encoding(raw, writer(changed), binary, tokenizer)
        row.update(serialize_ns=micro(lambda: writer(g)), parse_ns=micro(lambda: reader(raw)))
        if kind == "tokens":
            row["vocabulary_units"] = len(raw)//2
        if kind == "nsb":
            row["nsd_bytes"] = len(patch)
    for kind, row in rows.items():
        if row is not None:
            row["engine"] = kind if kind in ("python", "c", "wasm") else "nvm"
    return g, rows


def structural(graphs, trials=300):
    """Same per-slot proposal list with one noise proposal and an available gold fallback.
    The mask rejects illegal roles, register ranges, or edges. It has no semantic oracle.
    """
    rng = Random(731)
    results = {}
    for name, g in graphs.items():
        outputs = {"raw": [0,0], "masked": [0,0]}
        removed = attempts = 0
        for _ in range(trials):
            noisy, draft = {}, Draft(g.entry, g.nodes)
            for i, row in sorted(g.nodes.items()):
                draft.feed(i, row[0])
                noisy[i] = [row[0]]
                for gold in row[1:]:
                    proposed = rng.choice([-1, 0, 1, 7, 42, 256, 999]) if rng.random() < .10 else gold
                    noisy[i].append(proposed)
                    attempts += 1
                    if proposed not in draft.domain(i):
                        removed += 1
                        proposed = gold
                    draft.feed(i, proposed)
            for key, fn in [("raw",lambda: Graph(g.entry, noisy)), ("masked", draft.finish)]:
                try:
                    got = fn()
                except Invalid:
                    continue
                outputs[key][0] += 1
                outputs[key][1] += int(got == g)
        results[name] = dict(trials=trials, counts_valid_exact=outputs, blocked=removed, slots=attempts)
    return results


def main():
    errors = {}
    try:
        import tiktoken
        tokenizer = tiktoken.get_encoding("o200k_base")
    except Exception as exc:
        tokenizer = None
        errors["tokenizer"] = str(exc)
    try:
        import wasmtime as wasm
    except ImportError as exc:
        wasm = None
        errors["wasmtime"] = str(exc)
    versions = {}
    for package in ["tiktoken", "wasmtime"]:
        try:
            versions[package] = importlib.metadata.version(package)
        except importlib.metadata.PackageNotFoundError:
            versions[package] = None
    graphs, rows, runtimes = {}, {}, {}
    for name in ORACLES:
        graphs[name], rows[name] = corpus(name, tokenizer, wasm)
        runtimes[name] = {}
        for engine, reps in [("python",105000),("c",21000),("wasm",1050),("nvm",420)]:
            if engine == "wasm" and wasm is None:
                continue
            try:
                if engine == "c":
                    versions["cc"] = build_c(name)
                runtimes[name][engine] = measure(name, engine, reps)
                print(name, engine, runtimes[name][engine]["median_ns"], "ns", flush=True)
            except (OSError, RuntimeError, TimeoutError) as exc:
                errors[f"{name}/{engine}"] = str(exc)
                runtimes[name][engine] = None
    results = dict(environment=dict(python=sys.version, platform=platform.platform(),
                   cpu=platform.processor(), logical_cpus=os.cpu_count(), versions=versions),
                   forms=rows, runs=runtimes, noise=structural(graphs),
                   model_trials={kind: None for kind in KINDS}, unavailable=errors)
    (HERE / "results.json").write_text(json.dumps(results, ensure_ascii=False, indent=2)+"\n", "utf8", newline="\n")
    print("Missing measurements:", errors)
    if any("wrong result" in s or "batch result" in s for s in errors.values()):
        raise AssertionError("semantic disagreement")


if __name__ == "__main__":
    main()
