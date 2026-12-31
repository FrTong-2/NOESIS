import base64
from fractions import Fraction
from itertools import product
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest
from uuid import uuid4
import xml.etree.ElementTree as ET

from noesis import Graph, Op, encode, decode
from noesis.asm import assemble
from noesis.core import load
from noesis.counters import translate, verify_prefixes
from noesis.turing import compress, pack, tape_table, three_graph, witness
from noesis.machine import VM, Limits
from noesis.cognition import Fact, Memory, Prediction, Tensor, assess, distribution, search, similarity
from noesis.sdk import structural_reach
from noesis.visual import dot
from reproduce import compare, config, ROOT, EX, RUST
from benchmarks.trials import summarize, score, LOADERS
from benchmarks.runtime import CORPUS, ORACLES
from .test_language import frame


class Proof(unittest.TestCase):
    def test_all_two_state_tables(self):
        self.assertEqual(verify_prefixes(),dict(programs=169,starts=1521,transitions=16323,halts=183,bounded=1338))

    def test_divisibility_macros(self):
        for reg in range(3):
            for instruction in [("+",reg,1),("-",reg,1,2)]:
                graph = translate(compress([instruction, (), ()]))
                for values in product(range(3), repeat=3):
                    machine = VM(graph)
                    machine.r[0] = pack(*values)
                    machine.run()
                    result = list(values)
                    result[reg] = result[reg]+1 if instruction[0]=="+" else max(0,result[reg]-1)
                    self.assertEqual(machine.r[:2],[pack(*result),0])
                    self.assertEqual(machine.pc, 2 if instruction[0]=="-" and values[reg] else 1)

    def test_tape_push_pop(self):
        for direction, left, right in product([-1,0,1],range(4),range(4)):
            table, pair = tape_table(3,{(0,1):(1,2,direction)},0)
            m = VM(three_graph(table,pair[0,1]))
            m.r[:2]=[left,right]
            m.run()
            if direction==1:
                expected = (left*3+2, right//3, right%3)
            elif direction==-1:
                expected = (left//3, right*3+2, left%3)
            else:
                expected = (left,right,2)
            self.assertEqual(m.r[:3],[*expected[:2],0])
            self.assertEqual(m.pc,pair[1,expected[2]])

    def test_compiled_witness(self):
        self.assertEqual(witness()["kernel_steps"],171)
        g = load(EX/"tape.nsb")
        self.assertEqual(set(r[0] for r in g.nodes.values()), {0,1,2})
        machine = VM(g)
        machine.run()
        self.assertEqual(machine.r[:2], [1,0])
        self.assertEqual(machine.pc,7)


class Examples(unittest.TestCase):
    def test_every_example(self):
        rows = config()
        self.assertEqual(len(rows),20)
        report = json.loads((EX/"report.json").read_text("utf8"))
        for key, case in rows.items():
            with self.subTest(key=key):
                g = assemble((EX/(key+".nsa")).read_text("utf8"))
                raw = (EX/(key+".nsb")).read_bytes()
                self.assertEqual(encode(g),raw)
                row, trail, _ = compare(key,case,raw,rust=RUST.is_file())
                self.assertEqual(len(trail),row["steps"])
                for k, v in row.items():
                    if k != "rust_trace_match":
                        self.assertEqual(report["cases"][key][k],v)
                self.assertEqual(dot(g),(EX/(key+".dot")).read_text("utf8"))
                doc = ET.parse(EX/(key+".svg"))
                labels = {a.get("id") for a in doc.iter() if a.get("id")}
                self.assertTrue(all("n"+str(i) in labels for i in g.nodes))

    def test_self_interpreter_changes_with_guest(self):
        g = load(EX/"20_self.nsb")
        self.assertEqual(set(g.nodes)-structural_reach(g),set(range(1000,1007)))
        for a, b in [(-9,11),(0,5),(7,0)]:
            changed = g.edit({1000:(Op.CONST,0,a,1001),1003:(Op.CONST,3,b,1004)})
            expected = VM(Graph(1000,changed.nodes)).run()
            self.assertEqual(VM(changed).run(),expected)
            self.assertEqual(int(expected),(a+2)*b)

    def test_counter_interpreter_different_input(self):
        g = load(EX/"19_counter.nsb")
        updates = {i:(op,r,0,e) for i,(op,*a) in g.nodes.items() if op == Op.CONST
                   for r,n,e in [a] if (r,n)==(6,5)}
        self.assertTrue(updates)
        self.assertEqual(VM(g.edit(updates)).run(),b"7\n0\n")

    def test_dynamic_release(self):
        vm = VM(load(EX/"17_dynamic.nsb"))
        vm.run()
        self.assertEqual(vm.mem,{})
        self.assertGreater(vm.peak_cells,0)

    def test_cli_workflow(self):
        temp = ROOT/(str(uuid4())+".nsb")
        def tool(name, *args):
            return subprocess.run([sys.executable,"-m","noesis",name,*args],cwd=ROOT,
                                  capture_output=True,check=True,timeout=10).stdout
        try:
            tool("nsasm",EX/"06_factorial.nsa","-o",temp)
            self.assertIn(b"nodes=7",tool("nsverify",temp))
            self.assertIn(b"mul",tool("nsdump",temp))
            self.assertIn(b"<svg",tool("nsgraph",temp))
            self.assertIn(b"digraph",tool("nsgraph",temp,"--format","dot"))
            self.assertEqual(tool("nsrun",temp),b"3628800\n")
            result = tool("nsdebug",temp,"--command","step","--command","continue")
            self.assertTrue(json.loads(result.splitlines()[-1])["halted"])
        finally:
            temp.unlink(missing_ok=True)

    @unittest.skipUnless(os.name=="nt","Windows launcher")
    def test_wrapper_exit_code(self):
        run = subprocess.run([str(ROOT/"nsrun.cmd"),"examples\\18_builder.nsb"],
                             cwd=ROOT,capture_output=True)
        self.assertEqual(run.returncode,2)
        self.assertIn(b"permission",run.stderr)

    @unittest.skipUnless(RUST.exists(),"build Rust release binary first")
    def test_rust_validation_and_boundaries(self):
        path = ROOT/(str(uuid4())+".nsb")
        def rust(raw, *args):
            path.write_bytes(raw)
            return subprocess.run([RUST,path,*args],capture_output=True,timeout=5)
        try:
            for payload in [b"\x00\xff",b"\0\x03\x07",b"\x80\0\0",b"\0\x05\0\x80\0\0",b"\0\0\0\0",
                            b"\x80\x80\x80\x80\x10\0",b"\0\x05\0"+b"\xff"*585+b"\x03\0"]:
                raw = frame(payload)
                with self.assertRaises(ValueError):
                    decode(raw)
                self.assertEqual(rust(raw,"--verify").returncode,2)
            for n in [(1<<4096)-1,1-(1<<4096),-13]:
                rows = {0:(5,0,n,1),1:(5,1,-5,2)}
                for op in range(10,20):
                    i = 2*(op-9)
                    rows[i]=(op,2,0,1,i+1)
                    rows[i+1]=(8,2,i+2)
                rows[22]=(20,2,0,23)
                rows[23]=(8,2,24)
                rows[24]=(0,)
                if abs(n)>1000:
                    rows = {0:(5,0,n,1),1:(8,0,2),2:(0,)}
                g = Graph(0,rows)
                self.assertEqual(rust(encode(g)).stdout,VM(g).run())
            bad = Graph(0,{0:(3,0)})
            self.assertIn(b"steps",rust(encode(bad),"--steps","7").stderr)
        finally:
            path.unlink(missing_ok=True)


class Experiments(unittest.TestCase):
    def test_tensor_and_evidence(self):
        t = Tensor((2,2),(1,2,3,4))
        self.assertEqual(t.at(1,0),3)
        with self.assertRaises(ValueError):
            t.at(2,0)
        kb = Memory()
        kb.predict(1,2,3,Fraction(1))
        kb.predict(3,2,4,Fraction(1,2))
        self.assertEqual(kb.conjunction([(1,2,3),(3,2,4)]),Fraction(1,2))
        self.assertIsNone(kb.conjunction([(1,2,5)]))
        self.assertIsNone(kb.plan(1,3,[2],3))
        kb.accept(Fact(1,2,3,"test A"))
        kb.accept(Fact(3,2,4,"test B"))
        plan = kb.plan(1,4,[2],2)
        self.assertTrue(kb.verify(plan,1,4,[2],2))
        self.assertFalse(kb.verify(plan,1,4,[9],2))
        self.assertIsNone(kb.plan(1,4,[2],1))

    def test_cognitive_boundary(self):
        g = load(EX/"02_add.nsb")
        p = Prediction(g,Fraction(2,3),"test candidate")
        wrong = Prediction(Graph(0,{0:(0,)}),Fraction(3,4),"prior")
        self.assertEqual(distribution([p,wrong])[0][1],Fraction(8,17))
        self.assertEqual(assess(p,[1,2],None).status,"unknown")
        self.assertEqual(assess(p,[],b"3\n").status,"trap")
        self.assertEqual(assess(p,[1,2],b"3\n").status,"match")
        self.assertEqual(assess(wrong,[1,2],b"3\n").status,"mismatch")
        self.assertEqual(search(lambda goal: [p,wrong],(),[([1,2],b"3\n")])[0][0],wrong)
        self.assertEqual(similarity([1,2],[1,3]),Fraction(1,2))

    def test_four_representations_same_semantics(self):
        for name, truth in ORACLES.items():
            for kind, ext in [("nsa","nsa"),("nsb","nsb"),("graph","json"),("tokens","nst")]:
                data = (CORPUS/f"{name}.{ext}").read_bytes()
                graph = LOADERS[kind](data)
                self.assertEqual(graph,load(CORPUS/f"{name}.nsb"))
                for n, expected in enumerate(truth):
                    m = VM(graph,[n])
                    self.assertEqual(m.run(),b"")
                    self.assertEqual(m.r[1],expected)

    def test_synthetic_trial_log(self):
        raw = (CORPUS/"affine.nsb").read_bytes()
        item = dict(form="nsb",task="affine",model="unit-test",trial=0,
                    attempts=[dict(payload_b64="?",completion_tokens=9),
                              dict(payload_b64=base64.b64encode(raw).decode(),completion_tokens=11)])
        row = summarize([item])[0]
        self.assertEqual((row["first_pass"],row["final_pass"],row["mean_repair_tokens"]),(0,1,11))
        with self.assertRaises(ValueError):
            summarize([item,item])
        self.assertEqual(score(dict(form="c",task="fib"),dict(syntax=True,outputs=[],grader_id="unit-test")),
                         (True,False))
