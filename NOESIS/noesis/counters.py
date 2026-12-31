"""Constructive embedding of a two-counter transition system into NSB."""
from itertools import product
from .core import Graph, Op, check, decode, encode
from .machine import VM


def translate(table, start=0):
    """Instructions are (), ('+', register, next), ('-', register, zero, nonzero)."""
    result = {}
    for i, ins in enumerate(table):
        if ins == ():
            result[i] = (Op.HALT,)
        else:
            check(ins[0] in ("+", "-") and len(ins) == (3 if ins[0] == "+" else 4)
                  and ins[1] in (0, 1), f"bad counter instruction {i}")
            result[i] = (Op.INC if ins[0] == "+" else Op.DEC, *ins[1:])
    return Graph(start, result)


def transition(table, state):
    q, x, y = state
    row = table[q]
    if not row:
        return None
    values = [x, y]
    r = row[1]
    if row[0] == "+":
        values[r] += 1
        target = row[2]
    elif values[r] == 0:
        target = row[2]
    else:
        values[r] -= 1
        target = row[3]
    return target, *values


def verify_prefixes(bound=12):
    options = [()] + [("+", *a) for a in product(range(2), repeat=2)]
    options += [("-", *a) for a in product(range(2), repeat=3)]
    counts = dict(programs=0, starts=0, transitions=0, halts=0, bounded=0)
    for table in product(options, repeat=2):
        graph = decode(encode(translate(table)))
        counts["programs"] += 1
        for x, y in product(range(3), repeat=2):
            state = (0, x, y)
            vm = VM(graph)
            vm.r[:2] = [x, y]
            counts["starts"] += 1
            for _ in range(bound):
                after = transition(table, state)
                vm.step()
                counts["transitions"] += 1
                if vm.halted != (after is None) or (vm.pc, *vm.r[:2]) != (after or state):
                    raise AssertionError((table, state, after, vm.state()))
                if vm.halted:
                    counts["halts"] += 1
                    break
                state = after
            else:
                counts["bounded"] += 1
    return counts


if __name__ == "__main__":
    import json
    print(json.dumps(verify_prefixes()))
