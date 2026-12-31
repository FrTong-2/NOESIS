"""End-to-end contracts for readable source, archive and native code."""
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest
from uuid import uuid4

from build_readable import cases, DIR
from noesis import Invalid, encode
from noesis.asm import assemble
from noesis.bundle import pack
from noesis.machine import VM
from noesis.semantic import compile_source, load_source
from reproduce import ROOT, RUST


class Readable(unittest.TestCase):
    def temp(self, suffix):
        path = ROOT / ("测试 " + uuid4().hex + suffix)
        self.addCleanup(path.unlink, missing_ok=True)
        return path

    def cli(self, *args, status=0):
        cmd = [sys.executable, "-m", "noesis", *args]
        proc = subprocess.run(cmd, cwd=ROOT, env=dict(os.environ, PYTHONUTF8="1"),
                              capture_output=True, timeout=20)
        self.assertEqual(proc.returncode, status, (args, proc.stderr.decode()))
        return proc

    def test_all_distributed_sources(self):
        for name, (_, _, inputs, expected) in cases().items():
            with self.subTest(name=name):
                source = DIR / (name + ".ns")
                unit = load_source(source)
                self.assertEqual(load_source(source.with_suffix(".nsp")), unit)
                self.assertEqual(encode(unit.graph), source.with_suffix(".nsb").read_bytes())
                for graph in (unit.graph, compile_source(unit.source, optimize=False).graph):
                    vm = VM(graph, inputs)
                    self.assertEqual(list(map(int, vm.run().splitlines())), expected)
                    self.assertEqual(vm.cursor, len(inputs))

    def test_archive_round_trip_and_explanations(self):
        src, bundle, out = self.temp(".ns"), self.temp(".nsp"), self.temp(".ns")
        raw = "\ufeff#  保留空格  \r\n平方(x) = x * x\r\nout 平方(input())  ".encode()
        src.write_bytes(raw)
        self.cli("nsasm", src, "-o", bundle)
        self.cli("nsdump", bundle, "--source", "-o", out)
        self.assertEqual(out.read_bytes(), raw)
        with_notes = self.cli("nsdump", bundle, "--explain").stdout.decode()
        self.assertIn("源码", with_notes)
        self.assertEqual(assemble(with_notes), compile_source(raw).graph)
        self.assertIn(b"source OK", self.cli("nsverify", bundle).stdout)
        debug = self.cli("nsdebug", bundle, "--command", "source", "--command", "continue",
                         "--input", "5").stdout.decode()
        self.assertIn("> 3 out 平方", debug)
        self.assertIn('"source"', debug)
        run = self.cli("nsrun", bundle, "--trace", "--input", "-7")
        self.assertEqual(run.stdout, b"49\n")
        self.assertTrue(any(json.loads(row)["calls"] == [3] for row in run.stderr.splitlines()))

    def test_reject_mismatched_bundle_and_lossy_source_guess(self):
        fake = self.temp(".nsp")
        fake.write_bytes(pack(b"out 1", compile_source("out 2").graph))
        for tool in ("nsrun", "nsverify"):
            proc = self.cli(tool, fake, status=2)
            self.assertEqual(proc.stdout, b"")
            self.assertIn("执行图不同", proc.stderr.decode())
        self.cli("nsdump", DIR/"matrix.nsb", "--source", status=2)
        src = self.temp(".ns")
        src.write_text("out 2")
        self.cli("nsasm", src, "-o", src, status=2)
        self.assertEqual(src.read_text(), "out 2")

    def test_exact_tensor_algebra(self):
        src = """
A = [[1, 2], [3, 4]]
v = [3, -1]
out A @ v
out v @ A
out v @ v
out dot(v, v)
out transpose(A)[1, 0]
out 6 - (A + 1)
out A >= 3
out len(A)
out [-11 // 3, 11 % -3]
out product([])
out sum(3..2)
"""
        for opt in (True, False):
            unit = compile_source(src, optimize=opt)
            self.assertEqual([v[1] for v in unit.outputs[:6]], [(2,), (2,), (), (), (), (2, 2)])
            actual = list(map(int, VM(unit.graph, []).run().splitlines()))
            self.assertEqual(actual, [1, 5, 0, 2, 10, 10, 2, 4, 3, 2, 1, 0, 0, 1, 1, 2, -4, -1, 1, 0])

    def test_ill_shaped_or_unresolved(self):
        for raw in ("out [[1], [2, 3]]", "out [1] @ [1, 2]", "out [1, 2] + [[2, 3]]",
                    "out [1][1]", "out len(5)", "out 3 if 1 else [3]", "out [[[]]]",
                    "x = 2\nx = 3\nout x", "f(x) = f(x)\nout f(5)", "f(x) = missing\nout 5",
                    "f(a, b) = [a, b]\nout fold(f, 0, 1..4)", "out dot([1], 3)", "out 3..5"):
            with self.subTest(source=raw), self.assertRaises(Invalid):
                compile_source(raw)

    @unittest.skipUnless(RUST.is_file(), "build the release NVM for native tests")
    def test_native_source_and_trap_origins(self):
        src = self.temp(".ns")
        src.write_text("倒数(x) = 1 // x\nout 倒数(input())", "utf8")
        for opts in ([], ["--native"], ["--native", "--slow"]):
            run = self.cli("nsrun", src, "--input", "0", *opts, status=2)
            self.assertEqual(run.stdout, b"")
            self.assertIn("第 1 行", run.stderr.decode())
            self.assertIn("调用行 2", run.stderr.decode())
        n = 2**130
        result = self.cli("nsrun", DIR/"affine.nsp", "--input", str(n), "--native")
        self.assertEqual(int(result.stdout), n*7+3)
