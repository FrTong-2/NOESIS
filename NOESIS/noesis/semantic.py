"""Compile readable NOESIS expressions to NSB 1.0, with explicit source origins.
Only shape, addresses and control structure are computed here. Scalar arithmetic,
including every dot product and range reduction, is performed by NVM nodes.
"""
from collections import ChainMap
from dataclasses import dataclass

from .bundle import MAX_PACKAGE, MAX_SOURCE, unpack
from .core import Graph, Invalid, Op, check, encode
from .lower import Builder, Origin, RegisterPressure, error
from .syntax import parse

MAX_STATIC = 65536
MAX_WORK = 1_000_000
ARITY = {"input": 0, "sum": 1, "product": 1, "transpose": 1, "len": 1, "abs": 1,
         "min": 2, "max": 2, "dot": 2, "fold": 3}
OPS = {"+": Op.ADD, "-": Op.SUB, "*": Op.MUL, "//": Op.DIV, "%": Op.MOD,
       "==": Op.EQ, "!=": Op.EQ, "<": Op.LT, ">": Op.LT, "<=": Op.LT, ">=": Op.LT}


@dataclass(frozen=True)
class Compilation:
    source: bytes
    graph: Graph
    origins: tuple[Origin, ...]
    # One row per 'out': expression line, static shape, emitted OUT node IDs.
    outputs: tuple
    peak_registers: int
    shared: int
    simplified: int


@dataclass(frozen=True)
class Value:
    shape: tuple[int, ...]
    regs: tuple[int, ...]

    def scalar(self, site):
        if self.shape:
            error(site, f"需要标量，收到形状 {self.shape}")
        return self.regs[0]


@dataclass(frozen=True)
class Interval:
    first: int
    last: int


def scalar(reg):
    return Value((), (reg,))


def array(v, site):
    if isinstance(v, Interval):
        error(site, "闭区间只能用于 sum、product 或传给函数归约")
    return v


def single(v, site):
    return array(v, site).scalar(site)


class Compiler:
    def __init__(self, optimize):
        self.b = Builder(optimize)
        self.globals = {}
        self.functions = {}
        self.outputs = []
        self.work = 0

    def charge(self, e, cost=1):
        self.work += cost
        if self.work > MAX_WORK:
            error(e, "静态展开工作量过大，请减少嵌套或改用运行时区间")

    def validate(self, e, local):
        """Resolve names before specialization, even inside uncalled definitions."""
        if e.kind == "name" and e.value not in local and e.value not in self.globals:
            error(e, f"名称 {e.value} 尚未定义")
        if e.kind == "call":
            name = e.value
            if name in ARITY:
                required = ARITY[name]
            elif name in self.functions:
                required = len(self.functions[name].params)
            else:
                error(e, f"未知函数 {name}，函数需先定义，当前不支持递归")
            if len(e.args) != required:
                error(e, f"{name} 需要 {required} 个参数，实际收到 {len(e.args)} 个")
            if name == "fold":
                fn, init, values = e.args
                if (fn.kind != "name" or fn.value not in self.functions
                        or len(self.functions[fn.value].params) != 2):
                    error(fn, "fold 的第一个参数应为已定义的双参数函数名")
                self.validate(init, local)
                self.validate(values, local)
                return
        if e.kind == "reduce":
            name, variable = e.value
            if name not in ("sum", "product"):
                error(e, "推导式仅支持 sum 和 product")
            self.validate(e.args[0], local)
            self.validate(e.args[1], local | {variable})
            return
        for arg in e.args:
            self.validate(arg, local)

    def build(self, raw, statements):
        for s in statements:
            if s.kind != "out" and (s.name in ARITY or s.name in self.globals or s.name in self.functions):
                error(s, f"名称 {s.name} 已定义，请为新概念使用另一个名字")
            if len(s.params) != len(set(s.params)):
                error(s, "函数参数重名")
            self.validate(s.expr, set(s.params))
            if s.kind == "def":
                self.functions[s.name] = s
                continue
            v = self.expr(s.expr, self.globals)
            if s.kind == "let":
                self.globals[s.name] = v
            else:
                v = array(v, s)
                ids = tuple(self.b.emit(s, Op.OUT, r) for r in v.regs)
                self.outputs.append((s.line, v.shape, ids))
        check(self.outputs, "请至少写一条 out 表达式")
        g, peak = self.b.finish(statements[-1])
        encode(g)  # Require that every successful compilation can actually be serialized.
        return Compilation(raw, g, tuple(self.b.origins), tuple(self.outputs), peak,
                           self.b.shared, self.b.simplified)

    def expr(self, e, env):
        self.charge(e)
        kind, key, args = e.kind, e.value, e.args
        b = self.b
        if kind == "name":
            return env[key]
        if kind == "int":
            return scalar(b.value(e, Op.CONST, key))
        if kind == "index":
            src = array(self.expr(args[0], env), e)
            for index in key:
                if not src.shape or index >= src.shape[0]:
                    error(e, f"下标 {index} 超出形状 {src.shape}，下标从 0 开始")
                width = src.shape[1] if len(src.shape) > 1 else 1
                self.charge(e, width)
                src = Value(src.shape[1:], src.regs[index*width:(index+1)*width])
            return src
        if kind == "list":
            parts = [array(self.expr(x, env), x) for x in args]
            shape = parts[0].shape if parts else ()
            if len(shape) >= 2 or any(v.shape != shape for v in parts):
                error(e, "请使用等长的行构成矩阵，最多支持二维")
            count = sum(len(v.regs) for v in parts)
            self.charge(e, count)
            if count > MAX_STATIC or len(parts) > MAX_STATIC:
                error(e, "数组过大")
            return Value((len(parts), *shape), tuple(r for v in parts for r in v.regs))
        if kind == "if":
            c = single(self.expr(args[0], env), args[0])
            return self.choose(e, c, lambda: self.expr(args[1], env), lambda: self.expr(args[2], env))
        if kind == "reduce":
            name, binder = key
            domain = self.expr(args[0], env)
            def body(r):
                return single(self.expr(args[1], ChainMap({binder: scalar(r)}, env)), args[1])
            return self.reduce(e, name, domain, body)
        if kind == "call":
            if key == "fold":
                init = array(self.expr(args[1], env), args[1])
                domain = self.expr(args[2], env)
                return self.fold(e, self.functions[args[0].value], init, domain)
            values = [self.expr(x, env) for x in args]
            if key in self.functions:
                return self.call(e, self.functions[key], values)
            return self.builtin(e, key, values)
        left = self.expr(args[0], env)
        if kind == "unary":
            v = array(left, e)
            if key == "+":
                return v
            if key == "not":
                return scalar(b.value(e, Op.NOT, v.scalar(e)))
            zero = b.value(e, Op.CONST, 0)
            return self.binary(e, "-", scalar(zero), v)
        if key in ("and", "or"):
            c = single(left, e)
            def truth():
                r = single(self.expr(args[1], env), args[1])
                return scalar(b.value(e, Op.NOT, b.value(e, Op.NOT, r)))
            if key == "and":
                return self.choose(e, c, truth, lambda: scalar(b.value(e, Op.CONST, 0)))
            return self.choose(e, c, lambda: scalar(b.value(e, Op.CONST, 1)), truth)
        right = self.expr(args[1], env)
        if key == "..":
            return Interval(single(left, e), single(right, e))
        x, y = array(left, e), array(right, e)
        if key == "@":
            return self.matmul(e, x, y)
        return self.binary(e, key, x, y)

    def call(self, site, fn, values):
        if len(self.b.calls) >= 48:
            error(site, "函数展开层数超过 48")
        self.b.calls.append(site.line)
        try:
            return self.expr(fn.expr, ChainMap(dict(zip(fn.params, values)), self.globals))
        except Invalid as exc:
            raise Invalid(f"{exc}（{fn.name} 调用于第 {site.line} 行）") from exc
        finally:
            self.b.calls.pop()

    def choose(self, e, cond, yes, no):
        """Generate both arms, but execute only the chosen arm, including any INPUT."""
        b = self.b
        br = b.emit(e, Op.BR, cond)
        with b.region():
            left = array(yes(), e)
            dest = tuple(b.value(e, Op.MOV, reg) for reg in left.regs)
        skip = b.emit(e, Op.JUMP)
        b.edges(br, br + 1, b.here)
        with b.region():
            right = array(no(), e)
            if left.shape != right.shape:
                error(e, f"条件的两个结果形状不同 {left.shape} 和 {right.shape}")
            for d, reg in zip(dest, right.regs):
                b.emit(e, Op.MOV, d, reg)
        b.edges(skip, b.here)
        return Value(left.shape, dest)

    def binary(self, e, key, x, y):
        if x.shape and y.shape and x.shape != y.shape:
            error(e, f"{key} 左右形状不匹配 {x.shape} 和 {y.shape}，仅标量可广播")
        shape = x.shape or y.shape
        count = len(x.regs if x.shape else y.regs)
        self.charge(e, count)
        result = []
        for i in range(count):
            a = x.regs[i if x.shape else 0]
            b = y.regs[i if y.shape else 0]
            if key in (">", "<="):
                a, b = b, a
            r = self.b.value(e, OPS[key], a, b)
            if key in ("!=", "<=", ">="):
                r = self.b.value(e, Op.NOT, r)
            result.append(r)
        return Value(shape, tuple(result))

    def matmul(self, e, a, b):
        if not a.shape or not b.shape or a.shape[-1] != b.shape[0]:
            error(e, f"@ 需要左侧最后一维等于右侧第一维，收到 {a.shape} 和 {b.shape}")
        n = a.shape[-1]
        m = a.shape[0] if len(a.shape) == 2 else 1
        p = b.shape[1] if len(b.shape) == 2 else 1
        if m*p > MAX_STATIC:
            error(e, "矩阵结果过大")
        self.charge(e, m*p*(1+n))
        regs = []
        for i in range(m):
            for j in range(p):
                products = (self.b.value(e, Op.MUL, a.regs[i*n+k], b.regs[k*p+j]) for k in range(n))
                regs.append(self.fold_regs(e, Op.ADD, products))
        return Value(a.shape[:-1] + b.shape[1:], tuple(regs))

    def fold_regs(self, e, op, regs):
        result = None
        for r in regs:
            result = r if result is None else self.b.value(e, op, result, r)
        if result is None:
            result = self.b.value(e, Op.CONST, int(op == Op.MUL))
        return result

    def reduce(self, e, name, domain, body=None):
        b = self.b
        op = Op.ADD if name == "sum" else Op.MUL
        if not isinstance(domain, Interval):
            if not domain.shape:
                error(e, f"{name} 需要向量、矩阵或闭区间")
            self.charge(e, len(domain.regs))
            regs = (body(r) for r in domain.regs) if body else iter(domain.regs)
            return scalar(self.fold_regs(e, op, regs))

        acc = b.fresh()
        b.emit(e, Op.CONST, acc, int(op == Op.MUL))
        def update(i):
            term = body(i) if body else i
            b.emit(e, op, acc, acc, term)
        self.loop(e, domain, update)
        return scalar(acc)

    def fold(self, e, fn, init, domain):
        """Specialize a named state transition, with simultaneous assignment."""
        def advance(state, item):
            result = array(self.call(e, fn, [state, scalar(item)]), e)
            if result.shape != init.shape:
                error(e, f"fold 必须保持状态形状 {init.shape}，实际得到 {result.shape}")
            return result
        if not isinstance(domain, Interval):
            if not domain.shape:
                error(e, "fold 需要向量、矩阵或闭区间")
            state = init
            for r in domain.regs:
                state = advance(state, r)
            return state

        b = self.b
        state = Value(init.shape, tuple(b.value(e, Op.MOV, r) for r in init.regs))
        def update(i):
            new = advance(state, i)
            # Snapshot only those values needed after an earlier write (e.g. swap).
            snapshots, written = {}, set()
            for dst, src in zip(state.regs, new.regs):
                if src in written and src not in snapshots:
                    snapshots[src] = b.value(e, Op.MOV, src)
                if dst != src:
                    written.add(dst)
            for dst, src in zip(state.regs, new.regs):
                if dst != src:
                    b.emit(e, Op.MOV, dst, snapshots.get(src, src))
        self.loop(e, domain, update)
        return state

    def loop(self, e, domain, update):
        # Private mutable index. Check before increment so an inclusive upper
        # bound at the largest representable integer cannot cause overflow.
        b = self.b
        i = b.value(e, Op.MOV, domain.first)
        empty = b.value(e, Op.LT, domain.last, i)
        skip = b.emit(e, Op.BR, empty)
        head = b.here
        with b.region():
            update(i)
            more = b.value(e, Op.LT, i, domain.last)
            branch = b.emit(e, Op.BR, more)
            tail = b.emit(e, Op.INC, i, head)
            b.loops[head] = tail
        b.edges(skip, b.here, head)
        b.edges(branch, tail, b.here)

    def builtin(self, e, name, args):
        if name == "input":
            return scalar(self.b.value(e, Op.INPUT))
        if name in ("sum", "product"):
            return self.reduce(e, name, args[0])
        v = array(args[0], e)
        if name == "len":
            if not v.shape:
                error(e, "len 需要向量或矩阵")
            return scalar(self.b.value(e, Op.CONST, v.shape[0]))
        if name == "transpose":
            if len(v.shape) != 2:
                error(e, "transpose 需要二维矩阵")
            m, n = v.shape
            self.charge(e, m*n)
            return Value((n, m), tuple(v.regs[i*n+j] for j in range(n) for i in range(m)))
        if name == "dot":
            other = array(args[1], e)
            if len(v.shape) != 1 or len(other.shape) != 1:
                error(e, "dot 需要两个等长向量")
            return self.matmul(e, v, other)
        a = v.scalar(e)
        if name == "abs":
            zero = self.b.value(e, Op.CONST, 0)
            cond = self.b.value(e, Op.LT, a, zero)
            return self.choose(e, cond, lambda: scalar(self.b.value(e, Op.SUB, zero, a)), lambda: v)
        other = array(args[1], e)
        cond = self.b.value(e, Op.LT, a, other.scalar(e))
        lo, hi = (v, other) if name == "min" else (other, v)
        return self.choose(e, cond, lambda: lo, lambda: hi)


def compile_source(source, *, optimize=True):
    """Compile bytes or a Unicode string. Preserve the original bytes for export."""
    try:
        raw = source.encode("utf8") if isinstance(source, str) else source
        check(isinstance(raw, bytes) and len(raw) <= MAX_SOURCE, "源码必须为不超过 1 MiB 的 UTF-8")
        statements = parse(raw.decode("utf8"))
        try:
            return Compiler(optimize).build(raw, statements)
        except RegisterPressure:
            if not optimize:
                raise
            # Sharing extends lifetimes. Recompute instead of rejecting a graph
            # that fits without common-subexpression elimination.
            return Compiler(False).build(raw, statements)
    except UnicodeError as exc:
        raise Invalid("源码必须为有效 UTF-8") from exc
    except RecursionError as exc:
        raise Invalid("表达式或函数展开嵌套过深") from exc


def load_source(path):
    """Load editable source or verify a source archive against its embedded graph."""
    from pathlib import Path
    path = Path(path)
    packaged = path.suffix.lower() == ".nsp"
    with path.open("rb") as stream:
        raw = stream.read((MAX_PACKAGE if packaged else MAX_SOURCE)+1)
    if not packaged:
        return compile_source(raw)
    source, stored = unpack(raw)
    result = compile_source(source)
    check(result.graph == stored, "NSP 源码重新编译后与归档内的执行图不同，拒绝运行")
    return result


def explain(compilation):
    """Annotated NSA remains valid assembly. Original source stays in the archive."""
    from .asm import dump
    lines = dump(compilation.graph).splitlines()
    for i, origin in enumerate(compilation.origins, 1):
        stack = "".join(f" → {n}" for n in (*origin.calls, origin.line))
        lines[i] += f"  # 源码{stack} 行，列 {origin.col}"
    return "\n".join(lines) + "\n"
