"""Immutable port graphs and canonical NSB 1.0 wire format."""
from dataclasses import dataclass
from enum import IntEnum
from pathlib import Path
from struct import Struct
from types import MappingProxyType
from typing import Mapping
from zlib import crc32

ROWS = [s.split() for s in Path(__file__).with_name("isa.tsv").read_text("ascii").splitlines()]
NAMES = tuple(name for name, _ in ROWS)
SIG = tuple(s.strip("-") for _, s in ROWS)
Op = IntEnum("Op", {s.upper(): i for i, s in enumerate(NAMES)})
U32 = (1 << 32) - 1
MAX_NODES = 65536
MAX_BYTES = 4 << 20
MAX_BITS = 4096
HEADER = Struct("<4sBBHIII")
MAGIC = b"NSB\x1a"


class Invalid(ValueError):
    """An invalid graph, interchange representation or edit."""


def check(ok, reason):
    if not ok:
        raise Invalid(reason)


def valid_field(role, value):
    if type(value) is not int:
        return False
    if role == "k":
        return value.bit_length() <= MAX_BITS
    return 0 <= value <= (U32 if role == "e" else 255)


def node(index, record):
    check(valid_field("e", index), f"invalid node id {index!r}")
    check(isinstance(record, (tuple, list)) and record, f"node {index}: missing opcode")
    op, *args = record
    check(type(op) in (int, Op) and 0 <= op < len(SIG), f"node {index}: unknown opcode {op}")
    check(len(args) == len(SIG[op]), f"node {index}: expected {SIG[op]!r}")
    for pos, (role, v) in enumerate(zip(SIG[op], args)):
        check(valid_field(role, v), f"node {index} field {pos}: invalid {role}")
    return (int(op), *args)


def edges(record):
    return tuple(v for r, v in zip(SIG[record[0]], record[1:]) if r == "e")


@dataclass(frozen=True)
class Graph:
    entry: int
    nodes: Mapping[int, tuple[int, ...]]

    def __post_init__(self):
        check(isinstance(self.nodes, Mapping) and 1 <= len(self.nodes) <= MAX_NODES, "node count")
        table = {i: node(i, rec) for i, rec in self.nodes.items()}
        check(valid_field("e", self.entry) and self.entry in table, "missing entry")
        for i, rec in table.items():
            for target in edges(rec):
                check(target in table, f"node {i}: dangling edge {target}")
        object.__setattr__(self, "nodes", MappingProxyType(table))

    def edit(self, updates, remove=(), entry=None):
        result = dict(self.nodes)
        for i in remove:
            check(i in result and i not in updates, f"invalid deletion {i}")
            del result[i]
        result.update(updates)
        return Graph(self.entry if entry is None else entry, result)


def varint(n):
    check(n >= 0, "unsigned field")
    buf = bytearray()
    while n >= 128:
        buf.append(128 | (n & 127))
        n >>= 7
    buf.append(n)
    return buf


def zig(n):
    return 2 * n if n >= 0 else -2 * n - 1


def unzig(n):
    return n // 2 if n % 2 == 0 else -(n // 2) - 1


class Reader:
    def __init__(self, data):
        self.data, self.pos = data, 0

    def byte(self):
        if self.pos >= len(self.data):
            raise Invalid(f"truncated at payload byte {self.pos}")
        self.pos += 1
        return self.data[self.pos - 1]

    def uint(self, bits=32):
        n = 0
        for shift in range(0, bits, 7):
            b = self.byte()
            n |= (b & 127) << shift
            if b < 128:
                check(not shift or b, "nonminimal varint")
                check(n.bit_length() <= bits, "varint overflow")
                return n
        raise Invalid("excessive varint length")

    def record(self):
        i, op = self.uint(), self.byte()
        check(op < len(SIG), f"node {i}: unknown opcode {op}")
        args = [unzig(self.uint(MAX_BITS + 1)) if s == "k"
                else self.uint() if s == "e" else self.byte() for s in SIG[op]]
        return i, (op, *args)


def pack_node(index, record):
    op, *args = record
    buf = varint(index)
    buf.append(op)
    for role, v in zip(SIG[op], args):
        if role == "k":
            buf.extend(varint(zig(v)))
        elif role == "e":
            buf.extend(varint(v))
        else:
            buf.append(v)
    return buf


def encode(graph):
    data = bytearray()
    for i in sorted(graph.nodes):
        data.extend(pack_node(i, graph.nodes[i]))
        check(len(data) <= MAX_BYTES, "payload too large")
    prefix = HEADER.pack(MAGIC, 1, 0, 0, len(data), graph.entry, 0)[:16]
    return prefix + crc32(data, crc32(prefix)).to_bytes(4, "little") + data


def decode(raw):
    check(HEADER.size <= len(raw) <= MAX_BYTES + HEADER.size, "invalid size")
    magic, major, minor, flags, length, entry, crc = HEADER.unpack_from(raw)
    check((magic, major, minor, flags) == (MAGIC, 1, 0, 0), "magic/version/flags")
    check(length == len(raw) - HEADER.size, "length mismatch")
    src = Reader(raw[HEADER.size:])
    check(crc == crc32(src.data, crc32(raw[:16])), "CRC mismatch")
    table, last = {}, -1
    while src.pos < length:
        i, rec = src.record()
        check(i > last, "IDs must strictly increase")
        check(len(table) < MAX_NODES, "node count")
        table[i], last = rec, i
    return Graph(entry, table)


def load(path):
    with open(path, "rb") as stream:
        return decode(stream.read(MAX_BYTES + HEADER.size + 1))
