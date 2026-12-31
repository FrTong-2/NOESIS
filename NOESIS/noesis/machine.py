"""Deterministic reference NVM. A fault leaves the failing transition uncommitted."""
from collections import deque
from dataclasses import dataclass
from typing import Protocol
from .core import Graph, Invalid, MAX_BITS, MAX_NODES, Op, U32, check, node


class Trap(RuntimeError):
    def __init__(self, pc, reason):
        self.pc, self.reason = pc, reason
        super().__init__(f"node {pc}: {reason}")


@dataclass(frozen=True)
class Limits:
    steps: int = 1_000_000
    cells: int = 65_536
    depth: int = 4_096
    output: int = 1 << 20
    bits: int = MAX_BITS
    builds: int = 256

    def __post_init__(self):
        check(all(type(n) is int and n >= 0 for n in vars(self).values()), "invalid limit")
        check(1 <= self.bits <= MAX_BITS, "invalid bit limit")


@dataclass(frozen=True)
class Rights:
    extend: bool = False
    replace: frozenset = frozenset()

    def __post_init__(self):
        object.__setattr__(self, "replace", frozenset(self.replace))


class Backend(Protocol):
    """Backends consume validated graphs, integer inputs and explicit budgets."""
    def execute(self, graph: Graph, inputs: tuple, limits: Limits, rights: Rights) -> tuple[bytes, dict]: ...


class VM:
    def __init__(self, graph, inputs=(), *, limits=Limits(), rights=Rights(), trace=None):
        self.graph, self.pc = graph, graph.entry
        self.limits, self.rights, self.trace = limits, rights, trace
        self.inputs = tuple(inputs)
        check(all(type(v) is int and v.bit_length() <= limits.bits for v in self.inputs),
              "invalid input")
        self.cursor = self.steps = self.peak_cells = self.peak_depth = self.builds = 0
        self.r, self.mem, self.stack, self.pending = [0] * 256, {}, [], {}
        self.output = bytearray()
        self.halted = False

    def stats(self):
        return dict(steps=self.steps, peak_cells=self.peak_cells, peak_depth=self.peak_depth,
                    output_bytes=len(self.output), nodes=len(self.graph.nodes), builds=self.builds)

    def state(self):
        return dict(pc=self.pc, halted=self.halted, registers={i: n for i, n in enumerate(self.r) if n},
                    memory=self.mem.copy(), stack=self.stack.copy(), pending=self.pending.copy(),
                    cursor=self.cursor, output_hex=self.output.hex(), **self.stats())

    def require(self, ok, reason):
        if not ok:
            raise Trap(self.pc, reason)

    def address(self, addr):
        self.require(0 <= addr <= U32, "address")
        return addr

    def write(self, reg, n):
        self.require(n.bit_length() <= self.limits.bits, "bits")
        self.r[reg] = n

    def store(self, base, values):
        self.address(base)
        self.address(base + len(values) - 1)
        size = len(self.mem)
        for k, v in enumerate(values, base):
            self.require(v.bit_length() <= self.limits.bits, "bits")
            size += int(v != 0) - int(k in self.mem)
        self.require(size <= self.limits.cells, "cells")
        for k, v in enumerate(values, base):
            if v:
                self.mem[k] = v
            else:
                self.mem.pop(k, None)
        self.peak_cells = max(self.peak_cells, size)

    def stage(self, addr, size):
        self.require(2 <= size <= 6, "record size")
        self.address(addr)
        self.address(addr + size - 1)
        i, *desc = [self.mem.get(k, 0) for k in range(addr, addr + size)]
        self.require(i not in self.pending, "duplicate pending")
        self.require(i in self.rights.replace if i in self.graph.nodes else self.rights.extend, "permission")
        self.require(self.builds < self.limits.builds, "builds")
        try:
            self.pending[i] = node(i, desc)
        except Invalid as exc:
            raise Trap(self.pc, "invalid record") from exc
        self.builds += 1

    def publish(self, target):
        self.require(self.pending and (target in self.pending or target in self.graph.nodes), "publish")
        try:
            updated = self.graph.edit(self.pending)
        except Invalid as exc:
            raise Trap(self.pc, "invalid graph") from exc
        self.graph = updated
        self.pending.clear()

    def step(self):
        self.require(not self.halted, "halted")
        self.require(self.steps < self.limits.steps, "steps")
        before = self.pc
        op, *a = self.graph.nodes[before]
        r = self.r
        nxt = a[-1] if a else before
        if op == Op.HALT:
            self.halted = True
        elif op == Op.INC:
            self.write(a[0], r[a[0]] + 1)
        elif op == Op.DEC:
            v = r[a[0]]
            self.require(v >= 0, "negative counter")
            if v == 0:
                nxt = a[1]
            else:
                self.write(a[0], v - 1)
        elif op == Op.JUMP:
            pass  # nxt is the sole edge
        elif op == Op.BR:
            nxt = a[1] if r[a[0]] else a[2]
        elif op == Op.CONST:
            self.write(a[0], a[1])
        elif op == Op.MOV:
            self.write(a[0], r[a[1]])
        elif op == Op.INPUT:
            self.require(self.cursor < len(self.inputs), "input")
            self.write(a[0], self.inputs[self.cursor])
            self.cursor += 1
        elif op in (Op.OUT, Op.BYTE):
            n = r[a[0]]
            if op == Op.BYTE:
                self.require(0 <= n <= 255, "byte")
                data = bytes([n])
            else:
                data = f"{n}\n".encode("ascii")
            self.require(len(self.output) + len(data) <= self.limits.output, "output")
            self.output.extend(data)
        elif Op.ADD <= op <= Op.XOR:
            x, y = r[a[1]], r[a[2]]
            if op in (Op.DIV, Op.MOD):
                self.require(y != 0, "divide by zero")
            if op == Op.ADD: v = x + y
            elif op == Op.SUB: v = x - y
            elif op == Op.MUL: v = x * y
            elif op == Op.DIV: v = x // y
            elif op == Op.MOD: v = x % y
            elif op == Op.EQ: v = int(x == y)
            elif op == Op.LT: v = int(x < y)
            elif op == Op.AND: v = x & y
            elif op == Op.OR: v = x | y
            else: v = x ^ y
            self.write(a[0], v)
        elif op == Op.NOT:
            self.write(a[0], int(not r[a[1]]))
        elif op == Op.LOAD:
            self.write(a[0], self.mem.get(self.address(r[a[1]]), 0))
        elif op == Op.STORE:
            self.store(r[a[0]], [r[a[1]]])
        elif op == Op.CALL:
            self.require(len(self.stack) < self.limits.depth, "depth")
            self.stack.append(a[1])
            self.peak_depth = max(self.peak_depth, len(self.stack))
            nxt = a[0]
        elif op == Op.RET:
            self.require(self.stack, "empty stack")
            nxt = self.stack.pop()
        elif op == Op.STAGE:
            self.stage(r[a[0]], r[a[1]])
        elif op == Op.PUBLISH:
            nxt = r[a[0]]
            self.publish(nxt)
        elif op == Op.INSPECT:
            i, base = r[a[1]], r[a[2]]
            self.require(i in self.graph.nodes, "unknown node")
            values = (i, *self.graph.nodes[i])
            self.require(len(values).bit_length() <= self.limits.bits, "bits")
            self.store(base, values)
            self.write(a[0], len(values))
        else:
            raise Trap(self.pc, "unknown opcode")
        self.pc = nxt
        self.steps += 1
        if self.trace is not None:
            self.trace(dict(step=self.steps, node=before, op=op, next=nxt))
        return nxt

    def run(self, quantum=None):
        end = None if quantum is None else self.steps + quantum
        while not self.halted and (end is None or self.steps < end):
            self.step()
        return bytes(self.output)


class Reference:
    def execute(self, graph, inputs=(), limits=Limits(), rights=Rights()):
        vm = VM(graph, inputs, limits=limits, rights=rights)
        return vm.run(), vm.stats()


def schedule(machines, quantum=1):
    """Round robin with isolated state. Yield (index, steps, trap or None)."""
    check(type(quantum) is int and quantum > 0, "invalid quantum")
    queue = deque(enumerate(machines))
    while queue:
        i, vm = queue.popleft()
        try:
            vm.run(quantum)
        except Trap as error:
            yield i, vm.steps, error
            continue
        if not vm.halted:
            queue.append((i, vm))
        yield i, vm.steps, None
