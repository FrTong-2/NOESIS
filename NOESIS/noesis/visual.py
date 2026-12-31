"""Dependency-free static graph renderers. Non-local jumps use separate tracks."""
from html import escape
from .core import NAMES, Op, SIG, edges

PORTS = {Op.DEC: ("=0", ">0"), Op.BR: ("T", "F"), Op.CALL: ("call", "return")}


def label(record):
    op, *args = record
    return NAMES[op].upper() + "  " + "   ".join(
        (f"r{v}" if role in "dr" else str(v)) for role, v in zip(SIG[op], args) if role != "e")


def dot(g):
    lines = ['digraph NOESIS {', '  node [shape=box, fontname="Consolas"];',
             f'  entry [shape=point]; entry -> n{g.entry};']
    for i, rec in sorted(g.nodes.items()):
        lines.append(f'  n{i} [label="{i}   {label(rec)}"];')
        for j, target in enumerate(edges(rec)):
            port = PORTS.get(rec[0], ("",))[j]
            lines.append(f'  n{i} -> n{target} [label="{port}"];')
    return "\n".join(lines + ["}", ""])


def svg(g, title="NOESIS", visits=None):
    visits = visits or {}
    ids = sorted(g.nodes)
    index = {v: j for j, v in enumerate(ids)}
    height = 126 + 70 * len(ids)
    # Sweep intervals in order of their first endpoint. Reuse tracks after last use.
    links, direct = [], []
    for i in ids:
        src, rec = index[i], g.nodes[i]
        for j, target in enumerate(edges(rec)):
            dst = index[target]
            port = PORTS.get(rec[0], ("",))[j]
            if dst == src+1 and j == 0:
                direct.append((src, port))
            else:
                links.append((min(src, dst), max(src, dst), src, dst, j, port))
    tracks, ends = [], {1: [], -1: []}
    for lo, hi, s, t, j, port in sorted(links):
        sign = 1 if t > s or (s == t and j == 1) else -1
        lanes = ends[sign]
        lane = next((k for k, end in enumerate(lanes) if end < lo), len(lanes))
        if lane == len(lanes):
            lanes.append(hi)
        else:
            lanes[lane] = hi
        tracks.append((sign, lane, s, t, j, port))
    left = 86 + 24 * len(ends[-1])
    card = 420
    width = left + card + 86 + 24 * len(ends[1])
    def y(k):
        return 116 + 70*k
    lines = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">',
             f'<title>{escape(title)}</title>',
             '<style>text{font:14px Consolas,monospace;fill:#152f44}.tag{font-size:12px;fill:#607788}.main{font-weight:bold}.port{font-size:12px;fill:#904401;paint-order:stroke;stroke:#f6f8fa;stroke-width:4px}</style>',
             '<defs><marker id="end" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="5" markerHeight="5" orient="auto"><path d="M0 0 L10 5 L0 10Z" fill="#496b81"/></marker></defs>',
             '<rect width="100%" height="100%" fill="#f6f8fa"/>',
             f'<text x="{left}" y="34" class="main">{escape(title[:36])}</text>',
             f'<text x="{left}" y="59" class="tag">NSB 1.0    /    {len(ids)} NODES    /    ENTRY {g.entry}</text>',
             '<g fill="none" stroke="#496b81" stroke-width="1.7" marker-end="url(#end)">']
    labels = []
    mid = left + card//2
    for s, port in direct:
        lines.append(f'<path d="M{mid} {y(s)+22} v26"/>')
        if port:
            labels.append((mid+8, y(s)+39, port))
    for sign, lane, s, t, j, port in tracks:
        x = left if sign < 0 else left+card
        outside = x + sign*(68+24*lane)
        start = y(s) + (10 if j else 0)
        finish = y(t) - 12
        color = "#cf792d" if j else "#496b81"
        lines.append(f'<path stroke="{color}" d="M{x} {start} H{outside} V{finish} H{x}"/>')
        if port:
            labels.append((x + (8 if sign > 0 else -56), start+4, port))
    lines.append('</g>')
    for x, yy, text in labels:
        lines.append(f'<text class="port" x="{x}" y="{yy}">{escape(text)}</text>')
    for i in ids:
        yy = y(index[i])
        rec = g.nodes[i]
        fill = "#d1f5ea" if i == g.entry else "#ffe9d3" if rec[0] == Op.HALT else "#fff"
        name = label(rec)
        short = name if len(name) <= 31 else name[:28]+"..."
        lines.extend([f'<g id="n{i}"><title>{i} {escape(name)} | {edges(rec)}</title>',
                      f'<rect x="{left}" y="{yy-22}" width="{card}" height="44" rx="8" fill="{fill}" stroke="#b3c8d5"/>',
                      f'<text class="tag" x="{left+12}" y="{yy+5}">{i}</text>',
                      f'<text class="main" x="{left+99}" y="{yy+5}">{escape(short)}</text>'])
        if i in visits:
            lines.append(f'<text class="tag" x="{left+406}" y="{yy+5}" text-anchor="end">×{visits[i]}</text>')
        lines.append('</g>')
    return "\n".join(lines+["</svg>", ""])
