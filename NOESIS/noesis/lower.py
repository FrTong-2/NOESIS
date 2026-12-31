"""Virtual registers and explicit control edges for the readable frontend."""
from bisect import bisect_right
from collections import ChainMap
from contextlib import contextmanager
from dataclasses import dataclass
from heapq import heappop, heappush

from .core import Graph, Invalid, MAX_NODES, Op, SIG


@dataclass(frozen=True)
class Origin:
    line: int
    col: int
    calls: tuple[int, ...] = ()


def error(site, message):
    raise Invalid(f"第 {site.line} 行，第 {site.col} 列：{message}")


class RegisterPressure(Invalid):
    """May be recoverable by dropping sharing across distant statements."""


class Builder:
    def __init__(self, optimize):
        self.optimize = optimize
        self.rows = []
        self.origins = []
        self.calls = []
        self.loops = {}
        self.cache = ChainMap()
        self.next_value = 0
        self.shared = 0
        self.constants = {}
        self.simplified = 0

    @property
    def here(self):
        return len(self.rows)

    def fresh(self):
        value = self.next_value
        self.next_value += 1
        return value

    def emit(self, site, op, *args):
        i = self.here
        if i >= MAX_NODES:
            error(site, "展开后的图超过 65536 个节点，请缩小静态数组或使用区间归约")
        self.rows.append((op, *args))
        self.origins.append(Origin(site.line, site.col, tuple(self.calls)))
        return i

    def edges(self, row, *targets):
        self.rows[row] += targets

    @contextmanager
    def region(self):
        # A computation inside one branch or a possibly empty loop does not
        # dominate its exit. Never reuse its results outside that region.
        parent = self.cache
        self.cache = parent.new_child()
        try:
            yield
        finally:
            self.cache = parent

    def value(self, site, op, *args):
        """Reuse only pure instructions over immutable inputs in dominating regions."""
        if self.optimize and op in (Op.ADD, Op.MUL, Op.SUB):
            # Both operands have already been evaluated. Do not remove reads
            # or potentially trapping subexpressions, even in 0 * expression.
            x, y = args
            a, b = self.constants.get(x), self.constants.get(y)
            identity = int(op == Op.MUL)
            if b == identity or (op == Op.MUL and a == 0):
                self.simplified += 1
                return x
            if (op != Op.SUB and a == identity) or (op == Op.MUL and b == 0):
                self.simplified += 1
                return y
        key = (op, *args)
        if op in (Op.ADD, Op.MUL, Op.EQ):
            key = (op, *sorted(args))
        share = self.optimize and op not in (Op.MOV, Op.INPUT)
        if share and key in self.cache:
            self.shared += 1
            return self.cache[key]
        dst = self.fresh()
        self.emit(site, op, dst, *args)
        if share:
            self.cache[key] = dst
            if op == Op.CONST:
                self.constants[dst] = args[0]
        return dst

    def finish(self, site):
        self.emit(site, Op.HALT)
        for i, row in enumerate(self.rows):
            # All non-branching instructions with a missing final edge fall
            # through to the next generated record, regardless of source IDs.
            if len(row) == len(SIG[row[0]]):
                self.rows[i] = (*row, i + 1)
        registers, peak = self._allocate()
        nodes = {}
        for i, (op, *args) in enumerate(self.rows):
            nodes[i] = (op, *(registers[v] if role in "rd" else v
                              for role, v in zip(SIG[op], args)))
        return Graph(0, nodes), peak

    def _allocate(self):
        """Conservative intervals over structured branches and nested loops.
        A value defined before a loop and used inside it must survive the back edge.
        """
        first, last = {}, {}
        heads = []
        for i, (op, *args) in enumerate(self.rows):
            while heads and self.loops[heads[-1]] < i:
                heads.pop()
            if i in self.loops:
                heads.append(i)
            for kind, v in zip(SIG[op], args):
                if kind not in "rd":
                    continue
                start = first.setdefault(v, i)
                k = bisect_right(heads, start)
                end = self.loops[heads[k]] if k < len(heads) else i
                last[v] = max(last.get(v, i), end)
        free = list(range(256))
        active, assigned, peak = [], {}, 0
        for v, start in first.items():
            while active and active[0][0] < start:
                heappush(free, heappop(active)[1])
            if not free:
                loc = self.origins[start]
                raise RegisterPressure(f"第 {loc.line} 行，第 {loc.col} 列：同时存活的值超过 256 个寄存器，请缩小数组或拆分计算")
            reg = assigned[v] = heappop(free)
            heappush(active, (last[v], reg))
            peak = max(peak, len(active))
        return assigned, peak
