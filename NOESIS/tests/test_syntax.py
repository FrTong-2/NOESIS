import unittest
from dataclasses import FrozenInstanceError
from unittest.mock import patch

from noesis.core import Invalid, MAX_BITS
from noesis.syntax import Expr, MAX_DEPTH, Stmt, parse


def tree(text):
    """Ignore locations when checking operator grouping."""
    def shape(n):
        if n.kind in ("int", "name"):
            return n.value
        tag = n.value if n.value is not None else n.kind
        return tag, *map(shape, n.args)

    return shape(parse("out " + text)[0].expr)


class Syntax(unittest.TestCase):
    def test_source_spans_and_immutable_records(self):
        text = "\ufeff# 按单价计算\r\n  数量 = input()\r\n  out  数量 + 3 # 注释"
        a, b = parse(text)
        self.assertEqual(a, Stmt("let", "数量", (), Expr("call", "input", (), 2, 8), 2, 3))
        args = (Expr("name", "数量", (), 3, 8), Expr("int", 3, (), 3, 13))
        self.assertEqual(b, Stmt("out", "", (), Expr("binary", "+", args, 3, 11), 3, 3))
        with self.assertRaises(FrozenInstanceError):
            b.expr.kind = "name"
        self.assertEqual(parse("  # 空白\r\n\n   \t"), ())

    def test_functions_and_multiline_lists(self):
        a, b, c = parse("总价(价格,\n 数量) = 价格 @ 数量\nf() = 3\n"
                        "out 总价(\n [1, 2], # 价格\n [3,\n 4])")
        self.assertEqual((a.kind, a.name, a.params, a.expr.value), ("def", "总价", ("价格", "数量"), "@"))
        self.assertEqual((b.kind, b.params), ("def", ()))
        self.assertEqual((c.expr.kind, c.expr.value), ("call", "总价"))
        self.assertEqual(c.expr.args[1].args[1], Expr("int", 4, (), 7, 2))
        self.assertEqual(tree("[[1,2],\n [3,4]]"), ("list", ("list", 1, 2), ("list", 3, 4)))
        self.assertEqual(tree("[]"), ("list",))
        self.assertEqual(tree("π2 + 总数_7"), ("+", "π2", "总数_7"))

    def test_precedence_and_associativity(self):
        self.assertEqual(tree("a-b-c"), ("-", ("-", "a", "b"), "c"))
        self.assertEqual(tree("x @ -y // +2 % 3"), ("%", ("//", ("@", "x", ("-", "y")), ("+", 2)), 3))
        self.assertEqual(tree("1+2..n-1"), ("..", ("+", 1, 2), ("-", "n", 1)))
        self.assertEqual(tree("not x == 0 and y or z"),
                         ("or", ("and", ("not", ("==", "x", 0)), "y"), "z"))
        self.assertEqual(tree("(1+2)*3 if a or b else c if d else e"),
                         ("if", ("or", "a", "b"), ("*", ("+", 1, 2), 3), ("if", "d", "c", "e")))
        for op in ("==", "!=", "<", "<=", ">", ">="):
            self.assertEqual(tree(f"x {op} y"), (op, "x", "y"))

    def test_reductions(self):
        self.assertEqual(tree("sum(i*i for i in 1..n)"),
                         (("sum", "i"), ("..", 1, "n"), ("*", "i", "i")))
        self.assertEqual(tree("product(x if x else 1 for x in xs)"),
                         (("product", "x"), "xs", ("if", "x", "x", 1)))
        self.assertEqual(tree("sum(product(i for i in row) for row in a)"),
                         (("sum", "row"), "a", (("product", "i"), "row", "i")))
        self.assertEqual(tree("sum(1..n)"), ("sum", ("..", 1, "n")))

    def test_literal_indices(self):
        self.assertEqual(parse("out A[1]")[0].expr,
                         Expr("index", (1,), (Expr("name", "A", (), 1, 5),), 1, 6))
        self.assertEqual(tree("M[0, 1]"), ((0, 1), "M"))
        self.assertEqual(tree("M[0][1]"), ((1,), ((0,), "M")))
        self.assertEqual(tree("f(x)[0]"), ((0,), ("f", "x")))
        self.assertEqual(tree("[4,5][0]"), ((0,), ("list", 4, 5)))
        self.assertEqual(tree("(A @ B)[1,0]"), ((1, 0), ("@", "A", "B")))
        self.assertEqual(tree("-A[1] @ B[0]"), ("@", ("-", ((1,), "A")), ((0,), "B")))
        self.assertEqual(tree("(-A)[1]"), ((1,), ("-", "A")))
        self.assertEqual(tree("sum(row[0] for row in A)"), (("sum", "row"), "A", ((0,), "row")))
        self.assertEqual(tree("M[0, # 列\n 12]"), ((0, 12), "M"))

    def test_bad_indices(self):
        for subscript in ["", "0,", "-1", "+2", "1+1", "x", "0,x", "0,1,2", "(0)", "0,-1", "0x1"]:
            with self.subTest(subscript=subscript), self.assertRaisesRegex(Invalid, "下标"):
                parse(f"out a[{subscript}]")
        with self.assertRaisesRegex(Invalid, "第 2 行，第 3 列"):
            parse("out a[0,\n  x]")
        with self.assertRaisesRegex(Invalid, "整数常量"):
            parse("out a[" + "8" * 5000 + "]")
        parse("out a" + "[0]" * (MAX_DEPTH - 1))
        with self.assertRaisesRegex(Invalid, "表达式"):
            parse("out a" + "[0]" * MAX_DEPTH)

    def test_diagnostic_location_and_invalid_grammar(self):
        with self.assertRaisesRegex(Invalid, "第 2 行，第 8 列"):
            parse("x = 1\r\nout 1+ @")
        with self.assertRaisesRegex(Invalid, "第 1 行，第 5 列"):
            parse("out [1,\n2")
        for source in [
            "x = 1; out x", "x = 2 out x", "1 = 2", "out = 3", "f(a,a) = a", "f(if) = if",
            "out 1/2", "out (1,2)", "out 1 < 2 <= 3", "out 1..2..3", "out 3 + not x",
            "out sum(1 for x in xs if x)", "out foo(i for i in xs)", "out input(,)",
            "out [1,,2]", "out [1,]", "out [1,2)", "out .", "out ()", "out if a else b",
            "out f(1,)", "out (", "out 0x10", "out 1.5", "out 4 if x", "out x[i]",
            "out __import__('os')", "out x.__class__", "out `x`", "out \x00", "out 1\u202e + 2",
        ]:
            with self.subTest(source=source), self.assertRaisesRegex(Invalid, "第 .+ 行，第 .+ 列"):
                parse(source)

    def test_limits(self):
        largest = (1 << MAX_BITS) - 1
        self.assertEqual(tree(str(largest)), largest)
        self.assertEqual(tree("-" + str(largest)), ("-", largest))
        self.assertEqual(tree("0" * 5000 + "1"), 1)
        for expression in [str(largest+1), "3" * 5000, "f(" * 500 + "x" + ")" * 500,
                           "-" * MAX_DEPTH + "x", "+".join(["a"] * (MAX_DEPTH + 1))]:
            with self.assertRaises(Invalid):
                parse("out " + expression)
        with patch("noesis.syntax.MAX_TOKENS", 2):
            self.assertEqual(tree(" 42 # 免费注释"), 42)
            with self.assertRaisesRegex(Invalid, "词元"):
                parse("out 4+2")
