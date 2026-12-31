"""Executable reductions: finite-state tape -> three counters -> two counters -> NSB.
All loops of the simulated machine run as guest INC/DEC nodes.
"""
from .core import Graph, Op, check, encode, decode
from .counters import translate
from .machine import VM

PRIMES = (2, 3, 5)


class Blocks:
    """Backpatch integer labels. Slots have no machine meaning until filled."""
    def __init__(self, count):
        self.rows = [None] * count

    def add(self, row):
        self.rows.append(row)
        return len(self.rows)-1

    def increments(self, counter, times, dest):
        for _ in range(times):
            dest = self.add(("+", counter, dest))
        return dest

    def drain(self, source, out, scale, dest):
        """While source is nonzero, transfer one unit as scale units."""
        loop = self.add(None)
        self.rows[loop] = ("-", source, dest, self.increments(out, scale, loop))
        return loop

    def divide(self, source, out, radix, exits):
        """Transfer quotient, dispatch by remainder. out starts empty."""
        tests = [self.add(None) for _ in range(radix)]
        wrap = self.add(("+", out, tests[0]))
        for k, pc in enumerate(tests):
            self.rows[pc] = ("-", source, exits[k], tests[k+1] if k+1 < radix else wrap)
        return tests[0]


def tape_table(radix, rules, initial):
    """(state, symbol) -> (new state, symbol written, displacement).
    A missing pair halts. State labels and symbols are integers.
    """
    check(type(radix) is int and radix >= 2, "alphabet")
    states = {initial}
    for (q, sym), (nxt, value, move) in rules.items():
        check(0 <= sym < radix and 0 <= value < radix and move in (-1, 0, 1), "tape rule")
        states.update((q, nxt))
    pairs = [(q, sym) for q in sorted(states) for sym in range(radix)]
    entry = {k: i for i, k in enumerate(pairs)}
    b = Blocks(len(pairs))
    for pair, address in entry.items():
        if pair not in rules:
            b.rows[address] = ()
            continue
        q, write, direction = rules[pair]
        if direction == 0:
            dest = entry[q, write]
        else:
            push, pop = (0, 1) if direction > 0 else (1, 0)
            exits = [b.drain(2, pop, 1, entry[q, digit]) for digit in range(radix)]
            read = b.divide(pop, 2, radix, exits)
            add = b.increments(push, write, read)
            restore = b.drain(2, push, 1, add)
            dest = b.drain(push, 2, radix, restore)
        # At each state boundary the scratch counter is zero.
        b.rows[address] = ("-", 2, dest, dest)
    return tuple(b.rows), entry


def pack(left, right, scratch=0):
    """External input coding. This does not run any machine instructions."""
    check(min(left, right, scratch) >= 0, "negative counter")
    return (2 ** left) * (3 ** right) * (5 ** scratch)


def compress(table):
    """Macro labels 0..len(table)-1 represent three-counter instruction boundaries."""
    b = Blocks(len(table))
    for pc, row in enumerate(table):
        if not row:
            b.rows[pc] = ()
            continue
        op, reg, *targets = row
        check(reg in (0, 1, 2) and op in ("+", "-"), "three-counter instruction")
        prime = PRIMES[reg]
        if op == "+":
            restore = b.drain(1, 0, 1, targets[0])
            entry = b.drain(0, 1, prime, restore)
        else:
            zero, positive = targets
            exits = [b.drain(1, 0, 1, positive)]
            repair = b.drain(1, 0, prime, zero)
            exits.extend(b.increments(0, k, repair) for k in range(1, prime))
            entry = b.divide(0, 1, prime, exits)
        # The second counter is empty at every source boundary.
        b.rows[pc] = ("-", 1, entry, entry)
    return tuple(b.rows)


def three_graph(table, start):
    return Graph(start, {i: (Op.HALT,) if not row else
                         (Op.INC if row[0] == "+" else Op.DEC, *row[1:])
                         for i, row in enumerate(table)})


def witness_program():
    # Write two adjacent 1s, read the first one back, erase it and move right.
    rules = {(0, 0): (1, 1, 1), (1, 0): (2, 1, -1), (2, 1): (3, 0, 1)}
    table, pairs = tape_table(2, rules, 0)
    start = pairs[0, 0]
    compiled = translate(compress(table), start)
    # A blank tape encodes as 1, so one extra INC supplies the input from all-zero registers.
    prefix = len(compiled.nodes)
    return table, pairs, compiled.edit({prefix: (Op.INC, 0, start)}, entry=prefix)


def witness():
    table, pairs, compiled = witness_program()
    direct = VM(decode(encode(three_graph(table, pairs[0, 0]))))
    machine = VM(decode(encode(compiled)))
    machine.step()
    boundaries = 0
    while not direct.halted:
        if (direct.pc != machine.pc or machine.r[0] != pack(*direct.r[:3]) or machine.r[1] != 0):
            raise AssertionError("broken boundary invariant")
        boundaries += 1
        direct.step()
        machine.step()
        while machine.pc >= len(table):
            machine.step()
    if not machine.halted or machine.pc != pairs[3, 1] or machine.r[:2] != [1, 0]:
        raise AssertionError("unexpected tape result")
    return dict(tape_steps=3, source_nodes=len(table), compiled_nodes=len(compiled.nodes),
                boundaries=boundaries, kernel_steps=machine.steps, final_state=3, head=1,
                left=0, right=0)


if __name__ == "__main__":
    import json
    print(json.dumps(witness()))
