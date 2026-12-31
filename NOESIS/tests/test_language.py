import contextlib
import io
import json
import random
import struct
from pathlib import Path
from uuid import uuid4
import unittest
from zlib import crc32

from noesis import Graph, Op, Invalid, encode, decode
from noesis.asm import assemble, dump
from noesis.cli import debugger
from noesis.core import HEADER, MAGIC, MAX_BITS, U32, load
from noesis.machine import Limits, Rights, VM, Trap, schedule
from noesis.sdk import (Draft, apply_delta, compose, delta, features, from_tokens, read_tokens,
                        structural_reach, token_bytes, tokens)
from reproduce import EX, ROOT


def frame(payload, entry=0):
    prefix = HEADER.pack(MAGIC, 1, 0, 0, len(payload), entry, 0)[:16]
    return prefix + struct.pack("<I", crc32(prefix + payload)) + payload


def program(text):
    return assemble("@ 0\n"+text)


class Binary(unittest.TestCase):
    def test_golden(self):
        g = assemble("@ 80\n80 const 0 -45 2\n2 out 0 5\n5 halt")
        self.assertEqual(encode(g).hex(), "4e53421a010000000b0000005000000094640f610208000505005005005902")
        self.assertEqual(VM(decode(encode(g))).run(), b"-45\n")
        self.assertEqual(assemble(dump(g)), g)

    def test_corruption_and_truncation(self):
        data = (EX/"06_factorial.nsb").read_bytes()
        for i in range(len(data)):
            with self.assertRaises(Invalid):
                decode(data[:i])
            for bit in range(8):
                with self.assertRaises(Invalid):
                    decode(data[:i]+bytes([data[i] ^ (1 << bit)])+data[i+1:])
        with self.assertRaises(Invalid):
            decode(data+b"\0")

    def test_invalid_even_with_valid_crc(self):
        for payload in [b"", b"\x00\xff", b"\x00\x03\x01", b"\x00\x01", b"\0\0\0\0",
                        b"\x80\0\0", b"\x80\x80\x80\x80\x10\0", b"\x01\0\0\0",
                        b"\0\x05\0\x80\0\0", b"\0\x05\0"+b"\x80"*586+b"\x01\0", b"\1\0"]:
            with self.subTest(payload=payload[:9]), self.assertRaises(Invalid):
                decode(frame(payload))

    def test_extreme_integers_and_ids(self):
        for v in [0,1,-1,63,64,-65, -64, 2047, 2048, (1<<MAX_BITS)-1, 1-(1<<MAX_BITS)]:
            g = Graph(U32, {0:(0,), U32:(Op.CONST,255,v,0)})
            self.assertEqual(g, decode(encode(g)))
            self.assertEqual(g, read_tokens(token_bytes(g)))
        for n in [1<<MAX_BITS, -(1<<MAX_BITS)]:
            with self.assertRaises(Invalid):
                Graph(0, {0:(Op.CONST,0,n,0)})

    def test_reject_bad_graphs(self):
        for src in ["0 halt", "@ 0\n0 halt", "0 halt\n0 halt", "0 call 0", "0 out 256 0",
                    "0 const 0 1 1", "0 ? 0"]:
            with self.assertRaises(Invalid):
                program(src) if src != "0 halt" else assemble(src)
        with self.assertRaises(Invalid):
            Graph(True, {1:(0,)})
        with self.assertRaises(Invalid):
            Graph(0, {0:(Op.INC, True, 0)})

    def test_random_roundtrip(self):
        rng = random.Random(1999)
        for _ in range(80):
            a, b = rng.sample(range(2**32), 2)
            v = rng.randrange(-2**300, 2**300)
            g = Graph(a, {b:(0,),a:(5,31,v,b)})
            self.assertEqual(g, decode(encode(g)))
            self.assertEqual(g, from_tokens(tokens(g)))


class Semantics(unittest.TestCase):
    def test_integer_logic(self):
        for a, b in [(-13, 4), (13, -4), (-13,-4), (7,7), (0,1)]:
            for op, ans in enumerate([a+b, a-b, a*b, a//b, a%b, int(a==b), int(a<b),
                                      a&b, a|b, a^b],10):
                g = Graph(0,{0:(7,0,1),1:(7,1,2),2:(op,0,0,1,3),3:(20,2,0,4),4:(0,)})
                m = VM(g,[a,b])
                m.run()
                self.assertEqual((m.r[0],m.r[2]),(ans,int(not ans)))

    def test_faults_are_atomic(self):
        cases = [
            ("0 jump 0",dict(steps=3),"steps"),
            ("0 call 0 0",dict(depth=2),"depth"),
            ("0 inc 0 0",dict(bits=3),"bits"),
            ("0 div 0 1 2 0",{},"divide by zero"),
            ("0 input 0 0",{},"input"),
            ("0 const 0 -1 1\n1 dec 0 0 0",{},"negative counter"),
            ("0 out 0 0",dict(output=1),"output"),
            ("0 ret",{},"empty stack"),
            ("0 const 0 256 1\n1 byte 0 1",{},"byte"),
            ("0 const 0 -1 1\n1 load 1 0 1",{},"address"),
            ("0 const 0 1 1\n1 store 0 0 1",dict(cells=0),"cells"),
            ("0 inspect 0 1 2 0",dict(cells=1),"cells"),
            ("0 const 0 4294967295 1\n1 inspect 0 1 0 1",{},"address"),
            ("0 publish 0",{},"publish"),
        ]
        for text, limits, reason in cases:
            vm = VM(program(text), limits=Limits(**limits))
            with self.subTest(reason=reason),self.assertRaisesRegex(Trap, reason):
                vm.run()
            before = vm.state()
            with self.assertRaisesRegex(Trap, reason):
                vm.step()
            self.assertEqual(vm.state(), before)

    def test_pause_resume_and_round_robin(self):
        a = VM(program("0 inc 1 1\n1 halt"))
        b = VM(program("0 ret"))
        c = VM(program("0 jump 0"),limits=Limits(steps=2))
        results = list(schedule([a,b,c]))
        self.assertEqual([i for i, _, _ in results], [0,1,2,0,2,2])
        self.assertEqual(a.r[1], 1)
        self.assertEqual(c.r[1], 0)
        self.assertIsInstance(results[-1][-1], Trap)
        with self.assertRaises(Trap):
            a.step()
        with self.assertRaises(Invalid):
            list(schedule([],0))

    def test_debugger_replay(self):
        path = ROOT / (str(uuid4())+".nsr")
        output = io.StringIO()
        try:
            with contextlib.redirect_stdout(output):
                debugger(VM(load(EX/"06_factorial.nsb")), ["step 5",f"save {path}","continue",
                                                          f"restore {path}", "continue"])
            states = [json.loads(s) for s in output.getvalue().splitlines()]
            self.assertEqual(states[1],states[-2])
            self.assertEqual(states[3],states[-1])
            self.assertTrue(states[-1]["halted"])
        finally:
            path.unlink(missing_ok=True)

    def test_staged_mutation(self):
        g = load(EX/"18_builder.nsb")
        vm = VM(g)
        with self.assertRaisesRegex(Trap,"permission"):
            vm.run()
        self.assertFalse(vm.pending)
        self.assertIs(g, vm.graph)
        vm = VM(g, rights=Rights(True),limits=Limits(builds=2))
        with self.assertRaisesRegex(Trap,"builds"):
            vm.run()
        self.assertEqual(len(vm.pending),2)
        self.assertIs(g, vm.graph)
        vm = VM(g, rights=Rights(True))
        vm.run(38)
        self.assertEqual(len(g.nodes),39)
        self.assertIs(vm.graph,g)
        vm.step()
        self.assertEqual(vm.pc,100)
        self.assertEqual(vm.run(),b"42\n")
        self.assertEqual(len(vm.graph.nodes),42)
        self.assertEqual(39,len(g.nodes))

    def test_scoped_replace_and_invalid_publish(self):
        g = program("0 stage 0 1 1\n1 publish 2\n2 jump 2")
        m = VM(g,rights=Rights(True))
        m.r[1:3] = [2,2]
        m.store(0,[2,0])
        with self.assertRaisesRegex(Trap,"permission"):
            m.step()
        m = VM(g,rights=Rights(replace={2}))
        m.r[1:3] = [2,2]
        m.store(0,[2,0])
        m.run()
        self.assertEqual(m.graph.nodes[2],(0,))
        m = VM(g,rights=Rights(True))
        m.r[1:3] = [3,3]
        m.store(0,[3,3,999])
        m.step()
        before = m.state()
        with self.assertRaisesRegex(Trap,"invalid graph"):
            m.step()
        self.assertIs(m.graph,g)
        self.assertEqual(m.state(),before)


class GraphSDK(unittest.TestCase):
    def test_edit_and_delta(self):
        a = program("0 inc 1 7\n7 halt")
        b = a.edit({0:(Op.INC,2,8),8:(0,)}, [7], entry=8)
        change = delta(a,b)
        self.assertEqual(apply_delta(a,change),b)
        for wrong_base, raw in [(b,change),(a,change[:-1]),(a,change+b"\0")]:
            with self.assertRaises(Invalid):
                apply_delta(wrong_base,raw)
        with self.assertRaises(Invalid):
            a.edit({},[7])
        self.assertEqual(a.nodes[7],(0,))
        with self.assertRaises(TypeError):
            a.nodes[7]=(Op.RET,)

    def test_partial_merge(self):
        one = Draft(8,[8,3]).feed(8,Op.CONST,1,-7)
        two = Draft(8,[8,3]).feed(3,Op.HALT)
        with self.assertRaises(Invalid):
            one.finish()
        with self.assertRaises(Invalid):
            one.feed(8,42)
        g = one.feed(8,3).merge(two).finish()
        self.assertEqual(g.entry,8)
        self.assertEqual(features(g),(8,[(3,0,0,0,0,0),(8,5,1,-7,3,0)],[(8,2,3)],[(8,1,1)]))
        with self.assertRaises(Invalid):
            one.merge(Draft(8,[8,3]).feed(8,0))

    def test_composition(self):
        g, ids = compose(program("0 const 1 9 2\n2 halt"),2,
                         program("0 inc 1 1\n1 out 1 2\n2 halt"))
        self.assertTrue(set(ids.values()).isdisjoint([0,2]))
        self.assertEqual(VM(g).run(),b"10\n")
        self.assertEqual(structural_reach(g),g.nodes.keys())
        with self.assertRaises(Invalid):
            compose(program("0 halt"),0,load(EX/"18_builder.nsb"))

    def test_invalid_tokens(self):
        for stream in [[],[8192],[0,0],[8192,8192,29],[8192,8192,1,3,8192],
                       [0x3000,0x2000,8192,0]]:
            with self.assertRaises(ValueError):
                from_tokens(stream)
        with self.assertRaises(Invalid):
            read_tokens(b"\x01")
