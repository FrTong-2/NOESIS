"""Optional line-oriented projection. All successor IDs are explicit."""
from .core import Graph, NAMES, Invalid, check, node


def assemble(text):
    nodes, entry = {}, None
    for line, raw in enumerate(text.splitlines(), 1):
        fields = raw.partition("#")[0].split()
        if not fields:
            continue
        try:
            if fields[0] == "@":
                check(entry is None and len(fields) == 2, "expected single entry")
                entry = int(fields[1])
                continue
            check(len(fields) >= 2, "expected node and opcode")
            i = int(fields[0])
            check(i not in nodes, f"duplicate {i}")
            op = NAMES.index(fields[1].lower())
            nodes[i] = node(i, (op, *map(int, fields[2:])))
        except ValueError as exc:
            raise Invalid(f"line {line}: {exc}") from exc
    return Graph(entry, nodes)


def dump(graph):
    lines = [f"@ {graph.entry}"]
    for i, (op, *args) in sorted(graph.nodes.items()):
        lines.append(" ".join(map(str, (i, NAMES[op], *args))))
    return "\n".join(lines) + "\n"
