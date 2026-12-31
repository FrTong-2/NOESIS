"""Command-line tools, also usable as python -m noesis TOOL ..."""
import argparse
import json
from pathlib import Path
import sys
from . import asm, visual
from .core import Invalid, check, encode, load
from .machine import Limits, Rights, Trap, VM
from .sdk import structural_reach


def debugger(vm, commands=None, compilation=None):
    """A replay checkpoint stores an ordinal only. The user supplies the original inputs and rights."""
    initial = vm.graph
    breaks = set()
    script = iter(commands) if commands is not None else None
    def show():
        state = vm.state()
        if compilation:
            state["source"] = vars(compilation.origins[vm.pc])
        print(json.dumps(state, sort_keys=True))
    show()
    while True:
        try:
            cmd = next(script) if script is not None else input("nsdebug> ")
        except (StopIteration, EOFError):
            return
        head, _, rest = cmd.strip().partition(" ")
        if head in ("q", "quit"):
            return
        try:
            if head in ("s", "step", ""):
                vm.run(int(rest or "1"))
            elif head in ("c", "continue"):
                while not vm.halted:
                    vm.step()
                    if vm.pc in breaks:
                        break
            elif head == "break":
                i = int(rest)
                breaks.symmetric_difference_update([i])
                print("breakpoints", sorted(breaks))
            elif head == "save":
                checkpoint = {"nsb": encode(initial).hex(), "steps": vm.steps, "inputs": vm.inputs}
                with open(rest, "x", encoding="utf8") as stream:
                    json.dump(checkpoint, stream)
            elif head == "restore":
                data = json.loads(Path(rest).read_text("utf8"))
                check(isinstance(data, dict) and data.get("nsb") == encode(initial).hex()
                      and data.get("inputs") == list(vm.inputs), "wrong program or inputs")
                count = data.get("steps")
                check(type(count) is int and 0 <= count <= vm.limits.steps, "checkpoint ordinal")
                replay = VM(initial, vm.inputs, limits=vm.limits, rights=vm.rights)
                replay.run(count)
                check(replay.steps == count, "unreachable ordinal")
                vm = replay
            elif head == "list":
                print(asm.dump(vm.graph), end="")
            elif head == "source" and compilation:
                line = compilation.origins[vm.pc].line
                for number, text in enumerate(compilation.source.decode("utf-8-sig").splitlines(), 1):
                    print(">" if line == number else " ", number, text)
            elif head not in ("p", "state"):
                print("step [N] | continue | break ID | state | list | source | save PATH | restore PATH | quit")
                continue
            show()
        except (ValueError, Trap, OSError) as error:
            if script is not None:
                raise
            print(error, file=sys.stderr)


def main(tool=None, args=None):
    if tool is None:
        if len(sys.argv) < 2 or sys.argv[1] not in TOOLS:
            print("python -m noesis {" + ",".join(TOOLS) + "} FILE [options]")
            return 0 if sys.argv[1:] == ["--help"] else 2
        tool, args = sys.argv[1], sys.argv[2:]
    inputs = ".ns / .nsp / .nsa" if tool == "nsasm" else ".ns / .nsp / .nsb"
    p = argparse.ArgumentParser(prog=tool, description=f"NOESIS 0.2   {inputs}")
    p.add_argument("file", type=Path, help="输入文件")
    if tool in ("nsasm", "nsdump", "nsgraph"):
        p.add_argument("-o", type=Path, required=tool == "nsasm")
    if tool == "nsgraph":
        p.add_argument("--format", choices=("svg", "dot"), default="svg")
    if tool == "nsdump":
        mode = p.add_mutually_exclusive_group()
        mode.add_argument("--source", action="store_true", help="从 .nsp 恢复逐字节相同的源码")
        mode.add_argument("--explain", action="store_true", help="列出每个节点对应的源码位置")
    if tool in ("nsrun", "nsdebug"):
        for key, default in vars(Limits()).items():
            p.add_argument("--"+key, type=int, default=default)
        p.add_argument("--input", type=int, action="append", default=[])
        p.add_argument("--allow-build", action="store_true")
        p.add_argument("--replace", type=int, action="append", default=[])
        if tool == "nsrun":
            p.add_argument("--stats", action="store_true")
            p.add_argument("--trace", action="store_true")
            p.add_argument("--native", action="store_true", help="用本项目的 Rust NVM 执行编译后的图")
            p.add_argument("--slow", action="store_true", help="禁用 64 位快速路径")
        else:
            p.add_argument("--command", action="append", help="repeatable scripted debugger command")
    ns = p.parse_args(args)
    compilation = None
    try:
        if getattr(ns, "o", None):
            check(not ns.o.exists() or not ns.file.samefile(ns.o), "输出文件不能覆盖输入文件")
        if ns.file.suffix.lower() in (".ns", ".nsp"):
            from .semantic import load_source
            compilation = load_source(ns.file)
        if tool == "nsasm":
            if ns.o.suffix.lower() == ".nsp":
                from .bundle import pack
                check(compilation is not None, "NSP 需要可读的 .ns 源码")
                ns.o.write_bytes(pack(compilation.source, compilation.graph))
            else:
                check(ns.o.suffix.lower() not in (".ns", ".nsa"), "请将二进制输出保存到 .nsb 或 .nsp")
                g = compilation.graph if compilation else asm.assemble(ns.file.read_text("utf-8-sig"))
                ns.o.write_bytes(encode(g))
            return 0
        g = compilation.graph if compilation else load(ns.file)
        if tool == "nsverify":
            print(f"NSB 1.0 OK nodes={len(g.nodes)} entry={g.entry} static_reach={len(structural_reach(g))}")
            if compilation:
                print(f"source OK outputs={[v[1] for v in compilation.outputs]} "
                      f"registers={compilation.peak_registers} shared={compilation.shared} "
                      f"simplified={compilation.simplified}")
        elif tool in ("nsgraph", "nsdump"):
            if tool == "nsdump":
                if ns.source or ns.explain:
                    check(compilation is not None, ".nsb 不包含高级源码，请使用 .ns 或 .nsp")
                if ns.source:
                    data = compilation.source
                elif ns.explain:
                    from .semantic import explain
                    data = explain(compilation)
                else:
                    data = asm.dump(g)
            else:
                data = visual.dot(g) if ns.format == "dot" else visual.svg(g, ns.file.stem)
            raw = data if isinstance(data, bytes) else data.encode("utf8")
            if ns.o:
                ns.o.write_bytes(raw)
            else:
                sys.stdout.buffer.write(raw)
        else:
            limits = Limits(**{k: getattr(ns, k) for k in vars(Limits())})
            rights = Rights(ns.allow_build, frozenset(ns.replace))
            if tool == "nsrun" and ns.native and not ns.trace:
                return native_run(g, compilation, ns, limits, rights)
            def trace(item):
                if compilation:
                    loc = compilation.origins[item["node"]]
                    item.update(line=loc.line, col=loc.col, calls=loc.calls)
                print(json.dumps(item), file=sys.stderr)
            vm = VM(g, ns.input, limits=limits, rights=rights, trace=trace if getattr(ns, "trace", False) else None)
            if tool == "nsdebug":
                debugger(vm, ns.command, compilation)
            else:
                sys.stdout.buffer.write(vm.run())
                if ns.stats:
                    print(json.dumps(vm.stats()), file=sys.stderr)
        return 0
    except (ValueError, Trap, OSError) as error:
        location = ""
        if isinstance(error, Trap) and compilation:
            loc = compilation.origins[error.pc]
            location = f"{ns.file.name} 第 {loc.line} 行，第 {loc.col} 列 "
            if loc.calls:
                location += "（调用行 " + " → ".join(map(str, loc.calls)) + "）"
        print(f"{tool}: {location}{error}", file=sys.stderr)
        return 2


def native_run(graph, compilation, ns, limits, rights):
    """Pass a canonical frame over stdin. Trace mode stays on the source-aware VM."""
    import re
    import subprocess
    exe = "nsrun.exe" if sys.platform == "win32" else "nsrun"
    command = [Path(__file__).resolve().parents[1] / "target" / "release" / exe, "-"]
    for key, value in vars(limits).items():
        command.extend(("--" + key, str(value)))
    for value in ns.input:
        command.extend(("--input", str(value)))
    for target in sorted(rights.replace):
        command.extend(("--replace", str(target)))
    if rights.extend:
        command.append("--allow-build")
    if ns.stats:
        command.append("--stats")
    if ns.slow:
        command.append("--slow")
    child = subprocess.run(command, input=encode(graph), capture_output=True)
    if child.returncode and compilation:
        match = re.search(rb"node (\d+): ([^\r\n]+)", child.stderr)
        if match and int(match[1]) < len(compilation.origins):
            raise Trap(int(match[1]), match[2].decode("utf8", "replace"))
    sys.stdout.buffer.write(child.stdout)
    sys.stderr.buffer.write(child.stderr)
    return child.returncode


def run(): return main("nsrun")
def assemble(): return main("nsasm")
def dump(): return main("nsdump")
def graph(): return main("nsgraph")
def debug(): return main("nsdebug")
def verify(): return main("nsverify")


TOOLS = ("nsrun", "nsasm", "nsdump", "nsgraph", "nsdebug", "nsverify")
