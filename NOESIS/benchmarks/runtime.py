"""Run pre-reviewed functions in fresh spawned workers; never load generated Python or C."""
import ctypes
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import time
from multiprocessing import get_context
from .corpus import affine, series, fib

ROOT = Path(__file__).resolve().parents[1]
CORPUS = ROOT / "benchmarks" / "corpus"
BUILD = ROOT / ".bench-build"
ORACLES = {
    "affine": [7*n + 3 for n in range(21)],
    "series": [n*(n+1)//2 + 3 for n in range(21)],
    "fib": [3,4,4,5,6,8,11,16,24,37,58,92,147,236,380,613,990,1600,2587,4184,6768],
}


def build_c(name):
    BUILD.mkdir(exist_ok=True)
    src = CORPUS / (name + ".c")
    if os.name == "nt":
        cl = shutil.which("cl")
        if not cl:
            finder = Path(os.environ.get("ProgramFiles(x86)", "")) / "Microsoft Visual Studio/Installer/vswhere.exe"
            if not finder.exists():
                raise FileNotFoundError("MSVC not detected")
            path = subprocess.check_output([finder, "-latest", "-products", "*", "-property",
                                            "installationPath", "-utf8"]).decode("utf8").strip()
            roots = sorted(Path(path).glob("VC/Tools/MSVC/*/bin/Hostx64/x64/cl.exe"))
            if not roots:
                raise FileNotFoundError("MSVC x64 not detected")
            cl = roots[-1]
        args = [cl, "/nologo", "/LD", "/O2", src, "/link", "/NOENTRY", "/NODEFAULTLIB",
                "/EXPORT:f", "/OUT:" + name + ".dll"]
    else:
        args = ["cc", "-shared", "-fPIC", "-O2", src, "-o", name + ".so"]
    result = subprocess.run(args, cwd=BUILD, capture_output=True, timeout=60)
    if result.returncode:
        raise RuntimeError((result.stdout + result.stderr).decode(errors="replace")[:400])
    return Path(args[0]).name + (" /O2" if os.name == "nt" else " -O2")


def working_set():
    if os.name == "nt":
        class Counters(ctypes.Structure):
            _fields_ = [("cb", ctypes.c_ulong), ("faults", ctypes.c_ulong),
                        ("peak", ctypes.c_size_t), ("other", ctypes.c_size_t * 7)]
        info = Counters()
        info.cb = ctypes.sizeof(info)
        ok = ctypes.windll.psapi.GetProcessMemoryInfo(ctypes.c_void_p(-1), ctypes.byref(info), info.cb)
        if not ok:
            raise OSError("GetProcessMemoryInfo failed")
        return info.peak
    import resource
    peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return peak if sys.platform == "darwin" else peak * 1024


def runner(name, engine):
    if engine == "python":
        return {"affine": affine, "series": series, "fib": fib}[name].f
    if engine == "c":
        dll = ctypes.CDLL(str(BUILD / (name + (".dll" if os.name == "nt" else ".so"))))
        f = dll.f
        f.argtypes = [ctypes.c_int]
        f.restype = ctypes.c_int
        return f
    if engine == "wasm":
        import wasmtime as w
        store = w.Store()
        module = w.Module(store.engine, (CORPUS / (name + ".wasm")).read_bytes())
        f = w.Instance(store, module, []).exports(store)["f"]
        return lambda n: f(store, n)
    if engine == "nvm":
        from noesis.core import load
        from noesis.machine import VM
        g = load(CORPUS / (name + ".nsb"))
        def reference(n):
            vm = VM(g, [n])
            vm.run()
            return vm.r[1]
        return reference
    raise ValueError(engine)


def _worker(conn, name, engine, reps):
    try:
        f = runner(name, engine)
        truth = ORACLES[name]
        if [f(i) for i in range(21)] != truth:
            raise AssertionError(f"{name} {engine} wrong result")
        def batch():
            start = time.perf_counter_ns()
            total = 0
            for i in range(reps):
                total += f(i % 21)
            end = time.perf_counter_ns()
            if total != (reps // 21)*sum(truth) + sum(truth[:reps % 21]):
                raise AssertionError("batch result")
            return (end - start) / reps
        conn.send(("ready", working_set()))
        while True:
            cmd = conn.recv()
            if cmd == "stop":
                break
            samples = [batch() for _ in range(cmd)]
            conn.send((samples, working_set()))
    except Exception as error:
        conn.send(("error", repr(error)))
    finally:
        conn.close()


def measure(name, engine, reps):
    ctx = get_context("spawn")
    processes, conns = [], []
    def receive(c):
        if not c.poll(90):
            raise TimeoutError("worker timeout")
        result, usage = c.recv()
        if result == "error":
            raise RuntimeError(usage)
        return result, usage
    try:
        for _ in range(2):
            parent, child = ctx.Pipe()
            p = ctx.Process(target=_worker, args=(child, name, engine, reps))
            p.start()
            child.close()
            conns.append(parent)
            processes.append(p)
        for c in conns:
            receive(c)
        conns[0].send(5)
        times, peak = receive(conns[0])
        single = statistics.median(times)
        dual = []
        for _ in range(3):
            t0 = time.perf_counter_ns()
            for c in conns:
                c.send(1)
            for c in conns:
                receive(c)
            dual.append((time.perf_counter_ns() - t0)/(2*reps))
        return dict(tested=21, reps=reps, median_ns=round(single, 2), samples_ns=times,
                    peak_process_bytes=peak, two_process_ns=dual,
                    throughput_ratio=round(single/statistics.median(dual), 3))
    finally:
        for c in conns:
            try:
                c.send("stop")
            except OSError:
                pass
            c.close()
        for p in processes:
            p.join(3)
            if p.is_alive():
                p.terminate()
                p.join()
