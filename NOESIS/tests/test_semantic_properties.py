"""Observable equivalence of optimized/unoptimized lowering and independent oracles."""
from random import Random
import unittest

from noesis.core import Invalid, decode, encode
from noesis.machine import Limits, Trap, VM
from noesis.semantic import compile_source


class SemanticProperties(unittest.TestCase):
    def check_program(self, source, inputs, output, *, reads=None, fault=None, bits=4096):
        """Compare outputs, consumed inputs and trap reason, not instruction counts."""
        expected = b"".join(f"{n}\n".encode() for n in output)
        builds = []
        for optimize in (False, True):
            with self.subTest(optimize=optimize, inputs=inputs):
                result = compile_source(source, optimize=optimize)
                builds.append(result)
                vm = VM(decode(encode(result.graph)), inputs, limits=Limits(bits=bits))
                if fault:
                    with self.assertRaises(Trap) as caught:
                        vm.run()
                    self.assertEqual(caught.exception.reason, fault)
                else:
                    vm.run()
                    self.assertTrue(vm.halted)
                self.assertEqual(bytes(vm.output), expected)
                self.assertEqual(vm.cursor, len(inputs) if reads is None else reads)
        return builds

    def test_branch_and_loop_local_expressions_do_not_escape(self):
        source = """x = input()
flag = input()
n = input()
out (x * 3 if flag else x + 7)
out sum(i + x * 3 for i in 1..n)
out (x + 7) + (x * 3)
out 3 * x"""
        for flag in (-1, 0, 1):
            for n in (-5, 0, 1, 6):
                x = -8
                target = [x*3 if flag else x+7, sum(i+x*3 for i in range(1, n+1)),
                          (x+7)+(x*3), 3*x]
                self.check_program(source, [x, flag, n], target)

    def test_lazy_control_and_eager_arguments(self):
        source = """pick(x,y) = x if x else y
out 0 and input()
out 7 or (1 // 0)
out 0 * input()
out pick(input(), input())
out input() if input() else input()
out sum(input() for i in 4..2)
out input()"""
        self.check_program(source, [1, 2, 3, 0, 4, 5, 99], [0, 1, 0, 2, 4, 0, 5], reads=6)
        self.check_program("out 9\nout 0 * (input() // 0)", [42], [9], fault="divide by zero")
        self.check_program("out 0 * (input() + 1)", [7], [], fault="bits", bits=3)
        self.check_program("out 0 * input()", [], [], fault="input")

    def test_grouped_reads_and_repeated_function_calls(self):
        source = """twice(k) = k + k
read() = input()
out twice(read())
out read() - read()
out sum(twice(read()) for i in 1..3)
out input()"""
        self.check_program(source, [10, 9, 8, 1, 2, 3, 90], [20, 1, 12, 90])

    def test_simultaneous_fold_with_repeated_sources(self):
        source = """rotate(s, i) = [s[2], s[0], s[1], s[0]]
out fold(rotate, [2,3,5,7], 1..input())"""
        v = [2, 3, 5, 7]
        for n in range(7):
            self.check_program(source, [n], v)
            v = [v[2], v[0], v[1], v[0]]

    def test_nested_loops_and_lexical_scope(self):
        source = """i = input()
scaled(j) = i * j
next(s, i) = [s[1] + sum(scaled(j) + j*s[0] for j in 1..i), s[0] if i%2 else s[1]]
out fold(next, [1,2], 1..input())
out i"""
        for k in (-3, 0, 9):
            a, b = 1, 2
            for n in range(8):
                self.check_program(source, [k, n], [a, b, k])
                i = n+1
                a, b = b+sum(k*j+j*a for j in range(1, i+1)), a if i%2 else b

    def test_signed_bounds_and_no_increment_past_maximum(self):
        self.check_program("out sum(input()..input())", [-3, 3], [0], bits=4)
        self.check_program("out product(input()..input())", [7, -7], [1], bits=3)
        self.check_program("out sum(input()..input())", [7, 7], [7], bits=3)
        self.check_program("out sum(1 for i in 6..7)", [], [2], bits=3)
        self.check_program("out sum(1 for i in -7..7)", [], [], bits=3, fault="bits")

    def test_seeded_differential_reductions(self):
        rng = Random(731)
        source = """x = input()
y = input()
c = input()
term(j) = ((x + j) // c if c else y - j) + j * x
out sum(term(i) + term(i) for i in x..y)
out product((j % c if c else j) for j in x..y)
out (c and y) or x"""
        for _ in range(36):
            x, y, c = (rng.randrange(-5, 6) for _ in range(3))
            total, prod = 0, 1
            for j in range(x, y+1):
                total += 2 * (((x+j)//c if c else y-j) + j*x)
                prod *= j%c if c else j
            self.check_program(source, [x,y,c], [total, prod, int(bool((c and y) or x))])

    def test_shared_pure_paths_cut_work(self):
        source = "x = input()\ny = input()\nout (x*y + y*x) + (x*y + y*x)"
        plain, compact = self.check_program(source, [5, -12], [-240])
        self.assertLess(len(compact.graph.nodes), len(plain.graph.nodes))
        self.assertGreater(compact.shared, 0)

    def test_register_capacity_is_not_a_program_length_limit(self):
        values = list(range(257))*2
        source = "\n".join(f"out {i}" for i in values)
        self.check_program(source, [], values)
        # Distinct input effects really must remain live when returning the whole vector.
        with self.assertRaises(Invalid):
            compile_source("out [" + ",".join(["input()"]*257) + "]")
