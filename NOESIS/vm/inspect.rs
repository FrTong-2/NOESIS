//! Read-only, deterministic graph projections. No Graphviz dependency is
//! required to produce SVG. A source location always refers to the operation
//! that emitted the node, not to a reconstructed high-level expression.
use crate::{compiler::Origin, Node, Program};
use std::collections::HashMap;
use std::fmt::Write;

const SVG_LIMIT: usize = 1536;
const CARD: usize = 704;

fn operands(n: &Node) -> String {
    let [a, b, c, _] = n.arg;
    match n.op {
        0 => "stop".into(),
        1 => format!("r{a} = r{a} + 1"),
        2 => format!("if r{a} > 0, decrement r{a}"),
        3 => format!("go to #{a}"),
        4 => format!("r{a} != 0"),
        5 => format!("r{a} = {}", n.immediate),
        6 => format!("r{a} = r{b}"),
        7 => format!("r{a} = input()"),
        8 | 9 => format!("r{a}"),
        10..=19 => {
            let symbol = ["+", "-", "*", "//", "%", "==", "<", "&", "|", "^"];
            format!("r{a} = r{b} {} r{c}", symbol[(n.op - 10) as usize])
        }
        20 => format!("r{a} = not r{b}"),
        21 => format!("r{a} = mem[r{b}]"),
        22 => format!("mem[r{a}] = r{b}"),
        23 => format!("#{a}   return to #{b}"),
        24 => "resume caller".into(),
        25 => format!("base r{a}   size r{b}"),
        26 => format!("commit and go to node in r{a}"),
        27 => format!("r{a} = inspect(r{b}, r{c})"),
        _ => unreachable!("validated ISA"),
    }
}

fn edges(n: &Node) -> impl Iterator<Item = (u32, &'static str)> + '_ {
    n.roles()
        .iter()
        .zip(n.arg)
        .filter(|(role, _)| **role == b'e')
        .enumerate()
        .map(move |(i, (_, target))| {
            let port = match n.op {
                2 => ["=0", ">0"][i],
                4 => ["T", "F"][i],
                23 => ["call", "return"][i],
                _ => "",
            };
            (target, port)
        })
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn location(origins: Option<&[Origin]>, id: u32) -> String {
    origins
        .and_then(|list| list.get(id as usize))
        .map_or_else(String::new, |origin| {
            format!("L{}:{}", origin.loc.line, origin.loc.col)
        })
}

/// Source maps are dense, indexed by the compiler-generated node ID.
pub fn graph(program: &Program, origins: Option<&[Origin]>, dot: bool) -> Result<String, String> {
    if !dot && program.len() > SVG_LIMIT {
        return Err(format!(
            "SVG is limited to {SVG_LIMIT} nodes, use --format dot for this graph"
        ));
    }
    let mut ids: Vec<_> = program.nodes.keys().copied().collect();
    ids.sort_unstable();
    let names: Vec<_> = include_str!("../noesis/isa.tsv")
        .lines()
        .map(|line| line.split_once(' ').unwrap().0.to_ascii_uppercase())
        .collect();
    if dot {
        let mut out =
            String::from("digraph NOESIS {\n  node [shape=box, fontname=\"Consolas\"];\n");
        writeln!(out, "  entry [shape=point]; entry -> n{};", program.entry).unwrap();
        for id in ids {
            let n = &program.nodes[&id];
            let loc = location(origins, id);
            let text = format!("{id}   {}   {}   {loc}", names[n.op as usize], operands(n));
            // Only static instruction names, punctuation and numbers enter labels.
            writeln!(out, "  n{id} [label=\"{}\"];", text.trim_end()).unwrap();
            for (target, port) in edges(n) {
                writeln!(out, "  n{id} -> n{target} [label=\"{port}\"];").unwrap();
            }
        }
        out.push_str("}\n");
        Ok(out)
    } else {
        render_svg(program, &ids, &names, origins)
    }
}

fn row(i: usize) -> usize {
    118 + 84 * i
}

fn render_svg(
    program: &Program,
    ids: &[u32],
    names: &[String],
    origins: Option<&[Origin]>,
) -> Result<String, String> {
    let index: HashMap<_, _> = ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut direct = Vec::new();
    let mut jumps = Vec::new();
    for (s, id) in ids.iter().enumerate() {
        for (j, (target, port)) in edges(&program.nodes[id]).enumerate() {
            let t = index[&target];
            if t == s + 1 && j == 0 {
                direct.push((s, port));
            } else {
                jumps.push((s.min(t), s.max(t), s, t, j, port));
            }
        }
    }
    // Draw backward jumps on the left. Reuse a lane only after the previous
    // edge's interval has ended. This handles self-loops and nonmonotonic IDs.
    jumps.sort_unstable();
    let mut bounds = [Vec::new(), Vec::new()];
    let mut links = Vec::new();
    for (lo, hi, s, t, j, port) in jumps {
        let right = t > s || (s == t && j == 1);
        let tracks = &mut bounds[usize::from(right)];
        let lane = tracks
            .iter()
            .position(|&end| end < lo)
            .unwrap_or(tracks.len());
        if lane == tracks.len() {
            tracks.push(hi);
        } else {
            tracks[lane] = hi;
        }
        links.push((s, t, j, port, right, lane));
    }
    let left = 92 + 18 * bounds[0].len();
    let width = left + CARD + 92 + 18 * bounds[1].len();
    if width > 16384 {
        return Err("too many crossing edges for a readable SVG, use --format dot".into());
    }
    let height = row(ids.len()) - 23;
    let mut out = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">
<title>NOESIS control flow</title>
<style>text{{font:14px Consolas,monospace;fill:#16314a}}.id{{fill:#486375;font-size:13px}}.op{{font-weight:bold;fill:#146055}}.port{{font-size:12px;fill:#83480c;stroke:#f5f8fb;stroke-width:5px;paint-order:stroke}}.heading{{font-weight:bold;font-size:18px}}</style>
<defs><marker id="end" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="5" markerHeight="5" orient="auto"><path d="M0 0 L10 5 L0 10Z" fill="#58758d"/></marker></defs>
<rect width="100%" height="100%" fill="#f5f8fb"/>
<text class="heading" x="{left}" y="35">NOESIS  /  Control flow</text>
<text class="id" x="{left}" y="62">NSB 1.0   /   {} NODES   /   ENTRY #{}</text>
<g fill="none" stroke="#58758d" stroke-width="1.8" marker-end="url(#end)">
"##,
        ids.len(),
        program.entry
    );
    let mut labels = String::new();
    let mid = left + CARD / 2;
    for (s, port) in direct {
        writeln!(out, r#"<path d="M{mid} {} v34"/>"#, row(s) + 25).unwrap();
        if !port.is_empty() {
            writeln!(
                labels,
                r#"<text class="port" x="{}" y="{}">{}</text>"#,
                mid + 9,
                row(s) + 46,
                xml(port)
            )
            .unwrap();
        }
    }
    for (s, t, j, port, right, lane) in links {
        let x = if right { left + CARD } else { left };
        let delta = 68 + lane * 18;
        let outer = if right { x + delta } else { x - delta };
        let start = row(s) + j * 16;
        let finish = row(t) - 15;
        let color = if j == 0 { "#58758d" } else { "#c67b34" };
        writeln!(
            out,
            r#"<path stroke="{color}" d="M{x} {start} H{outer} V{finish} H{x}"/>"#
        )
        .unwrap();
        if !port.is_empty() {
            let label = if right { x + 8 } else { x - 58 };
            writeln!(
                labels,
                r#"<text class="port" x="{label}" y="{}">{}</text>"#,
                start + 4,
                xml(port)
            )
            .unwrap();
        }
    }
    out.push_str("</g>\n");
    out.push_str(&labels);
    for (i, &id) in ids.iter().enumerate() {
        let n = &program.nodes[&id];
        let y = row(i);
        let fill = if id == program.entry {
            "#d6f5e9"
        } else if n.op == 0 {
            "#ffead9"
        } else {
            "#fff"
        };
        let op = &names[n.op as usize];
        let loc = location(origins, id);
        let full = operands(n);
        // Operands are ASCII. Preserve the entire value in the tooltip and DOT.
        let short = if full.len() > 38 {
            format!("{}...{}", &full[..25], &full[full.len() - 9..])
        } else {
            full.clone()
        };
        let mut title = format!("#{id} {op} {full}  {loc}");
        for (target, port) in edges(n) {
            write!(title, "  {port} -> #{target}").unwrap();
        }
        writeln!(
            out,
            r##"<g id="n{id}"><title>{}</title>
<rect x="{left}" y="{}" width="{CARD}" height="50" rx="9" fill="{fill}" stroke="#b5cbd7"/>
<text class="id" x="{}" y="{}">#{id}</text>
<text class="op" x="{}" y="{}">{op}</text>
<text x="{}" y="{}">{}</text>
<text class="id" text-anchor="end" x="{}" y="{}">{loc}</text></g>"##,
            xml(&title),
            y - 25,
            left + 18,
            y + 5,
            left + 134,
            y + 5,
            left + 220,
            y + 5,
            xml(&short),
            left + CARD - 18,
            y + 5
        )
        .unwrap();
    }
    out.push_str("</svg>\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::Loc;

    #[test]
    fn graph_labels_keep_source_and_branch_ports() {
        let p = Program::assemble("@ 0\n0 lt 1 2 3 1\n1 br 1 2 0\n2 halt").unwrap();
        let origins = vec![
            Origin {
                loc: Loc { line: 7, col: 3 },
                calls: vec![]
            };
            3
        ];
        let svg = graph(&p, Some(&origins), false).unwrap();
        for part in [
            "id=\"n0\"",
            "L7:3",
            "r1 = r2 &lt; r3",
            ">T</text>",
            ">F</text>",
        ] {
            assert!(svg.contains(part), "{part}");
        }
        let dot = graph(&p, Some(&origins), true).unwrap();
        assert!(dot.contains("n1 -> n0 [label=\"F\"]"));
        assert!(dot.contains("n1 -> n2 [label=\"T\"]"));
        assert!(dot.contains("L7:3"));
    }

    #[test]
    fn sparse_ids_and_both_self_loop_ports() {
        let p = Program::assemble("@ 99\n99 dec 0 99 99").unwrap();
        let svg = graph(&p, None, false).unwrap();
        assert!(svg.contains("ENTRY #99"));
        assert!(svg.contains("&gt;0"));
        assert!(svg.contains("=0"));
        assert_eq!(
            graph(&p, None, true).unwrap().matches("n99 -> n99").count(),
            2
        );
    }

    #[test]
    fn large_graphs_offer_dot_without_svg_layout() {
        let mut text = "@ 0\n".to_owned();
        for id in 0..=SVG_LIMIT {
            writeln!(text, "{id} halt").unwrap();
        }
        let p = Program::assemble(&text).unwrap();
        assert!(graph(&p, None, false).unwrap_err().contains("--format dot"));
        assert!(graph(&p, None, true).unwrap().contains("digraph NOESIS"));
    }
}
