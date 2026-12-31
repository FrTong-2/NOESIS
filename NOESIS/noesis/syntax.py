"""Parser for the readable NOESIS layer. Source locations count Unicode characters."""
from dataclasses import dataclass
from typing import NoReturn

from .core import Invalid, MAX_BITS

MAX_DEPTH = 96
MAX_TOKENS = 262_144


@dataclass(frozen=True, slots=True)
class Expr:
    kind: str
    value: object
    args: tuple["Expr", ...]
    line: int
    col: int


@dataclass(frozen=True, slots=True)
class Stmt:
    kind: str
    name: str
    params: tuple[str, ...]
    expr: Expr
    line: int
    col: int


_KEYWORDS = {"out", "if", "else", "for", "in", "not", "and", "or"}
_PAIRS = {"(": ")", "[": "]"}
_DOUBLE = {"..", "//", "==", "!=", "<=", ">="}
_POWER = {
    "if": 1, "or": 2, "and": 3,
    # Prefix "not" binds at 4, so "not x == y" negates the comparison.
    "==": 5, "!=": 5, "<": 5, "<=": 5, ">": 5, ">=": 5,
    "..": 6, "+": 7, "-": 7, "*": 8, "@": 8, "//": 8, "%": 8,
}


@dataclass(frozen=True, slots=True)
class _Token:
    text: str
    line: int
    col: int

    def error(self, message: str) -> NoReturn:
        raise Invalid(f"第 {self.line} 行，第 {self.col} 列：{message}")

    def node(self, kind, value, *args):
        return Expr(kind, value, args, self.line, self.col)


def _tokens(text):
    text = text.removeprefix("\ufeff").replace("\r\n", "\n").replace("\r", "\n")
    opens = []
    line, start, i, count = 1, 0, 0, 0
    while i < len(text):
        ch = text[i]
        if ch in " \t":
            i += 1
            continue
        if ch == "#":
            end = text.find("\n", i)
            i = len(text) if end == -1 else end
            continue
        if ch == "\n":
            if not opens:
                yield _Token("\n", line, i - start + 1)
            i += 1
            line, start = line + 1, i
            continue

        begin = i
        i += 1
        if ch.isidentifier():
            # Include valid continuation characters such as combining accents.
            while i < len(text) and ("a" + text[i]).isidentifier():
                i += 1
        elif "0" <= ch <= "9":
            while i < len(text) and "0" <= text[i] <= "9":
                i += 1
        elif text[begin:i+1] in _DOUBLE:
            i += 1
        elif ch not in "()[],=+-*@%<>":
            reason = "整数除法请用 //" if ch == "/" else f"无法识别的字符 {ch!r}"
            _Token(ch, line, begin - start + 1).error(reason)

        token = _Token(text[begin:i], line, begin - start + 1)
        count += 1
        if count > MAX_TOKENS:
            token.error(f"程序超过 {MAX_TOKENS} 个词元")
        if ch in _PAIRS:
            opens.append(token)
            if len(opens) > MAX_DEPTH:
                token.error(f"括号嵌套超过 {MAX_DEPTH} 层")
        elif ch in ")]":
            if not opens or _PAIRS[opens[-1].text] != ch:
                token.error(f"无法匹配右括号 {ch}")
            opens.pop()
        yield token
    if opens:
        opens[-1].error(f"缺少右括号 {_PAIRS[opens[-1].text]}")
    yield _Token("", line, i - start + 1)


class _Parser:
    def __init__(self, text):
        self.stream = _tokens(text)
        self.current = next(self.stream)
        self.depth = 0

    def take(self, text):
        if self.current.text != text:
            return False
        self.current = next(self.stream)
        return True

    def expect(self, text):
        if not self.take(text):
            self.current.error(f"此处需要 {text}")

    def name(self):
        token = self.current
        if not token.text.isidentifier() or token.text in _KEYWORDS:
            token.error("此处需要名称，不能使用保留字")
        self.current = next(self.stream)
        return token.text

    def statement(self):
        first = self.current
        params = []
        if self.take("out"):
            kind, name = "out", ""
        else:
            kind, name = "let", self.name()
            if self.take("("):
                kind = "def"
                if not self.take(")"):
                    seen = set()
                    while True:
                        param = self.current
                        value = self.name()
                        if value in seen:
                            param.error("参数名重复")
                        seen.add(value)
                        params.append(value)
                        if not self.take(","):
                            break
                    self.expect(")")
            self.expect("=")
        expr = self.expression()
        if self.current.text not in ("", "\n"):
            self.current.error("语句尚有多余内容，请确认运算符或另起一行")
        # A long left-associative chain can be deep even with no nested parentheses.
        pending = [(expr, 1)]
        while pending:
            item, depth = pending.pop()
            if depth > MAX_DEPTH:
                _Token("", item.line, item.col).error(f"表达式超过 {MAX_DEPTH} 层，请用名称拆分")
            pending.extend((arg, depth + 1) for arg in item.args)
        return Stmt(kind, name, tuple(params), expr, first.line, first.col)

    def sequence(self, head, closing):
        is_call = closing == ")"
        items = []
        if not self.take(closing):
            items.append(self.expression())
            if is_call and self.current.text == "for":
                if head.text not in ("sum", "product"):
                    self.current.error("仅 sum 和 product 支持 for 归约")
                self.expect("for")
                variable = self.name()
                self.expect("in")
                source = self.expression(2)
                if self.current.text == "if":
                    self.current.error("不支持尾部 if 过滤，请在 for 前使用条件表达式")
                self.expect(")")
                return head.node("reduce", (head.text, variable), source, items[0])
            while self.take(","):
                items.append(self.expression())
            self.expect(closing)
        return head.node("call" if is_call else "list", head.text if is_call else None, *items)

    def prefix(self, minimum):
        token = self.current
        op = token.text
        if op in ("+", "-") or (op == "not" and minimum <= 4):
            self.take(op)
            return token.node("unary", op, self.expression(4 if op == "not" else 9))
        base = self.atom()
        count = 0
        while self.current.text == "[":
            bracket = self.current
            count += 1
            if count >= MAX_DEPTH:
                bracket.error(f"表达式超过 {MAX_DEPTH} 层，请用名称拆分")
            self.expect("[")
            indices = (self.integer(),)
            if self.take(","):
                indices += (self.integer(),)
            if self.current.text != "]":
                self.current.error("下标只能是一到两个非负十进制整数字面量")
            self.expect("]")
            base = bracket.node("index", indices, base)
        return base

    def integer(self):
        token = self.current
        if not token.text or not "0" <= token.text[0] <= "9":
            token.error("下标只能是非负十进制整数字面量")
        # Stop at the VM's integer bound, independently of host decimal limits.
        value = 0
        for digit in token.text:
            value = value * 10 + ord(digit) - ord("0")
            if value.bit_length() > MAX_BITS:
                token.error(f"整数常量超过 {MAX_BITS} 位")
        self.take(token.text)
        return value

    def atom(self):
        token = self.current
        op = token.text
        if self.take("("):
            result = self.expression()
            self.expect(")")
            return result
        if self.take("["):
            return self.sequence(token, "]")
        if op and "0" <= op[0] <= "9":
            return token.node("int", self.integer())
        if op.isidentifier() and op not in _KEYWORDS:
            self.name()
            return self.sequence(token, ")") if self.take("(") else token.node("name", op)
        token.error("此处需要表达式")

    def expression(self, minimum=1):
        self.depth += 1
        if self.depth > MAX_DEPTH:
            self.current.error(f"表达式嵌套超过 {MAX_DEPTH} 层")
        left = self.prefix(minimum)
        while (power := _POWER.get(self.current.text, 0)) >= minimum:
            op = self.current
            self.take(op.text)
            if op.text == "if":
                condition = self.expression(power + 1)
                self.expect("else")
                left = op.node("if", None, condition, left, self.expression(power))
            else:
                right = self.expression(power + 1)
                if power in (5, 6) and _POWER.get(self.current.text) == power:
                    self.current.error("比较不可连写，请用 and 连接" if power == 5 else "区间不可连写")
                left = op.node("binary", op.text, left, right)
        self.depth -= 1
        return left


def parse(text: str) -> tuple[Stmt, ...]:
    """Parse one statement per logical line. No name lookup or code execution."""
    if not isinstance(text, str):
        raise Invalid("第 1 行，第 1 列：源程序必须是文本")
    parser = _Parser(text)
    result = []
    while parser.current.text:
        if not parser.take("\n"):
            result.append(parser.statement())
    return tuple(result)
