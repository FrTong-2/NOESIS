"""Graph production, constrained slots, compositional edits and compact transfers."""
import struct
from zlib import crc32
from .core import (Graph, MAX_BITS, MAX_BYTES, MAX_NODES, Op, Reader, SIG, U32,
                   check, edges, encode, node, pack_node, unzig, valid_field, varint, zig)


def features(graph):
    """Lossless integer arrays: node rows, control triples, register use triples.
    Node fields are padded to four with 0; opcode defines the valid length.
    """
    rows, arcs, ports = [], [], []
    for i, (op, *args) in sorted(graph.nodes.items()):
        rows.append((i, op, *args, *([0] * (4 - len(args)))))
        for j, (role, value) in enumerate(zip(SIG[op], args)):
            if role == "e":
                arcs.append((i, j, value))
            elif role in "rd":
                ports.append((i, value, int(role == "d")))
                if op in (Op.INC, Op.DEC):
                    ports.append((i, value, 1))
    return graph.entry, rows, arcs, ports


def structural_reach(graph):
    """Static control reach, including call continuations. Ignores dynamic publication."""
    todo, seen = [graph.entry], set()
    while todo:
        i = todo.pop()
        if i not in seen:
            seen.add(i)
            todo.extend(edges(graph.nodes[i]))
    return seen


def compose(left, exit_id, right):
    """Connect one HALT to a freshly relabelled graph, sharing the machine state."""
    check(left.nodes.get(exit_id) == (Op.HALT,), "expected halt exit")
    check(len(left.nodes) + len(right.nodes) <= MAX_NODES, "node count")
    unused = (i for i in range(U32 + 1) if i not in left.nodes)
    ids = {i: next(unused) for i in sorted(right.nodes)}
    updates = {exit_id: (Op.JUMP, ids[right.entry])}
    for i, (op, *args) in right.nodes.items():
        check(op not in (Op.INSPECT, Op.PUBLISH, Op.STAGE), "explicit relocation needed for reflection")
        updates[ids[i]] = (op, *(ids[x] if role == "e" else x for role, x in zip(SIG[op], args)))
    return left.edit(updates), ids


class Draft:
    """Declare IDs before filling fields. Independently generated rows may be merged."""
    def __init__(self, entry, ids):
        self.entry, self.rows = entry, {}
        for i in ids:
            check(valid_field("e", i) and i not in self.rows and len(self.rows) < MAX_NODES, "invalid id")
            self.rows[i] = []
        check(valid_field("e", entry) and entry in self.rows, "missing entry")

    def domain(self, i):
        row = self.rows[i]
        if not row:
            return range(len(SIG))
        roles = SIG[row[0]]
        if len(row) > len(roles):
            return ()
        role = roles[len(row) - 1]
        if role == "e":
            return tuple(sorted(self.rows))
        if role == "k":
            return range(1 - (1 << MAX_BITS), 1 << MAX_BITS)
        return range(256)

    def feed(self, i, *values):
        for v in values:
            if type(v) is Op:
                v = int(v)
            check(type(v) is int and v in self.domain(i), f"node {i} slot {len(self.rows[i])} rejected")
            self.rows[i].append(v)
        return self

    def merge(self, other):
        check(self.entry == other.entry and self.rows.keys() == other.rows.keys(), "different skeleton")
        result = Draft(self.entry, self.rows)
        for i, a in self.rows.items():
            b = other.rows[i]
            n = min(len(a), len(b))
            check(a[:n] == b[:n], f"conflicting edit at {i}")
            result.feed(i, *(a if len(a) >= len(b) else b))
        return result

    def finish(self):
        return Graph(self.entry, self.rows)


def _digits(n):
    while n >= 4096:
        yield 0x3000 | (n & 4095)
        n >>= 12
    yield 0x2000 | n


def tokens(graph):
    """NS-T1 discrete vocabulary. Transport as little-endian uint16 words."""
    yield from _digits(graph.entry)
    for i, (op, *args) in sorted(graph.nodes.items()):
        yield from _digits(i)
        yield op
        for role, x in zip(SIG[op], args):
            if role == "e":
                yield from _digits(x)
            elif role == "k":
                yield from _digits(zig(x))
            else:
                yield 0x100 + x


def from_tokens(stream):
    src = iter(stream)

    def take():
        v = next(src, None)
        check(type(v) is int, "invalid or missing token")
        return v

    def number(first, bits):
        v, x = first, 0
        for shift in range(0, bits, 12):
            check(type(v) is int and 0x2000 <= v < 0x4000, "number token")
            x |= (v & 4095) << shift
            if v < 0x3000:
                check((not shift or v != 0x2000) and x.bit_length() <= bits, "noncanonical number")
                return x
            v = take()
        raise ValueError("too many digits")

    entry, table, last = number(take(), 32), {}, -1
    for token in src:
        i, op = number(token, 32), take()
        check(last < i and len(table) < MAX_NODES and 0 <= op < len(SIG), "invalid record")
        args = []
        for role in SIG[op]:
            t = take()
            if role == "e":
                args.append(number(t, 32))
            elif role == "k":
                args.append(unzig(number(t, MAX_BITS + 1)))
            else:
                check(256 <= t < 512, "register token")
                args.append(t - 256)
        last, table[i] = i, (op, *args)
    return Graph(entry, table)


def token_bytes(graph):
    return b"".join(struct.pack("<H", t) for t in tokens(graph))


def read_tokens(data):
    check(len(data) % 2 == 0, "odd token length")
    return from_tokens(t for t, in struct.iter_unpack("<H", data))


def _tag(g):
    return encode(g)[16:20]


def delta(old, new):
    """NSD1 replaces complete records; checksums detect stale bases, not malicious forgery."""
    gone = sorted(old.nodes.keys() - new.nodes.keys())
    changed = sorted(i for i, n in new.nodes.items() if old.nodes.get(i) != n)
    data = bytearray(b"NSD1" + _tag(old) + _tag(new))
    for n in [new.entry, len(gone), len(changed), *gone]:
        data.extend(varint(n))
    for i in changed:
        data.extend(pack_node(i, new.nodes[i]))
    return bytes(data) + struct.pack("<I", crc32(data))


def apply_delta(old, raw):
    check(19 <= len(raw) <= MAX_BYTES + 5 * MAX_NODES + 64, "delta size")
    check(raw[:4] == b"NSD1" and raw[4:8] == _tag(old), "stale delta")
    check(crc32(raw[:-4]) == int.from_bytes(raw[-4:], "little"), "delta crc")
    r = Reader(raw[12:-4])
    entry, n, m = r.uint(), r.uint(), r.uint()
    check(max(n, m) <= MAX_NODES, "delta count")
    gone = [r.uint() for _ in range(n)]
    check(gone == sorted(set(gone)), "unordered deletion")
    updates, last = {}, -1
    for _ in range(m):
        i, record = r.record()
        check(i > last and old.nodes.get(i) != record, "noncanonical edit")
        updates[i], last = record, i
    check(r.pos == len(r.data), "trailing delta bytes")
    new = old.edit(updates, gone, entry)
    check(_tag(new) == raw[8:12], "delta target")
    return new
