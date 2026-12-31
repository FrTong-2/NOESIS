//! Structured control flow, value sharing and register allocation for NSB 1.0.
use super::{Loc, Origin};
use crate::{Node, Program, MAX_BITS, MAX_NODES};
use num_bigint::BigInt;
use num_traits::{One, Zero};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

// While building the graph, register fields contain virtual IDs. Successors
// may be supplied later, when both arms of a branch have been emitted.
struct Row {
    node: Node,
    supplied: usize,
}

#[derive(Hash, PartialEq, Eq)]
enum Key {
    Literal(BigInt),
    Operation(u8, usize, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Known {
    Zero,
    One,
    Other,
}

pub struct Builder {
    optimize: bool,
    rows: Vec<Row>,
    origins: Vec<Origin>,
    known: Vec<Known>,
    scopes: Vec<HashMap<Key, usize>>,
    pub calls: Vec<usize>,
    pub shared: usize,
    pub simplified: usize,
    pub loops: HashMap<usize, usize>,
}

impl Builder {
    pub fn new(optimize: bool) -> Self {
        Self {
            optimize,
            rows: Vec::new(),
            origins: Vec::new(),
            known: Vec::new(),
            scopes: vec![HashMap::new()],
            calls: Vec::new(),
            shared: 0,
            simplified: 0,
            loops: HashMap::new(),
        }
    }

    pub fn is_one(&self, reg: usize) -> bool {
        self.known[reg] == Known::One
    }

    pub fn here(&self) -> usize {
        self.rows.len()
    }

    pub fn fresh(&mut self) -> usize {
        let id = self.known.len();
        self.known.push(Known::Other);
        id
    }

    pub fn emit(&mut self, loc: Loc, op: u8, args: &[usize]) -> Result<usize, String> {
        let id = self.here();
        if id >= MAX_NODES {
            return Err(loc.err("expanded graph exceeds 65536 nodes, use a range reduction"));
        }
        let mut node = Node::new(op).map_err(|msg| loc.err(msg))?;
        if args.len() > node.roles().len() {
            return Err(loc.err("too many instruction operands"));
        }
        for (i, &v) in args.iter().enumerate() {
            if node.roles()[i] == b'k' {
                node.immediate = v.into();
            } else {
                node.arg[i] = u32::try_from(v).map_err(|_| loc.err("operand out of range"))?;
            }
        }
        self.rows.push(Row {
            node,
            supplied: args.len(),
        });
        self.origins.push(Origin {
            loc,
            calls: self.calls.clone(),
        });
        Ok(id)
    }

    pub fn edges(&mut self, id: usize, targets: &[usize]) {
        let row = &mut self.rows[id];
        for &target in targets {
            // Edges reference graph positions bounded by MAX_NODES.
            if let Some(slot) = row.node.arg.get_mut(row.supplied) {
                *slot = target as u32;
            }
            row.supplied += 1;
        }
    }

    // An expression computed only in one branch or inside a possibly empty
    // loop is unavailable at that region's exit.
    pub fn enter(&mut self) {
        self.scopes.push(HashMap::new());
    }

    pub fn leave(&mut self) {
        self.scopes.pop();
    }

    fn lookup(&mut self, key: &Key) -> Option<usize> {
        let &reg = self.scopes.iter().rev().find_map(|scope| scope.get(key))?;
        self.shared += 1;
        Some(reg)
    }

    // A mutable accumulator must not alias a shared literal.
    pub fn init(&mut self, loc: Loc, dst: usize, n: BigInt) -> Result<usize, String> {
        if n.bits() > MAX_BITS {
            return Err(loc.err("literal exceeds 4096 bits"));
        }
        let id = self.emit(loc, 5, &[dst, 0])?;
        self.rows[id].node.immediate = n;
        Ok(id)
    }

    pub fn constant(&mut self, loc: Loc, n: BigInt) -> Result<usize, String> {
        let key = self.optimize.then(|| Key::Literal(n.clone()));
        if let Some(reg) = key.as_ref().and_then(|k| self.lookup(k)) {
            return Ok(reg);
        }
        let dst = self.fresh();
        if let Some(key) = key {
            self.known[dst] = if n.is_zero() {
                Known::Zero
            } else if n.is_one() {
                Known::One
            } else {
                Known::Other
            };
            self.scopes.last_mut().unwrap().insert(key, dst);
        }
        self.init(loc, dst, n)?;
        Ok(dst)
    }

    pub fn value(&mut self, loc: Loc, op: u8, args: &[usize]) -> Result<usize, String> {
        if let (5, &[n]) = (op, args) {
            return self.constant(loc, n.into());
        }
        // Both operands have already been evaluated. Simplifying 0*x keeps
        // any reads, divisions and other potentially trapping operations in x.
        if self.optimize && matches!(op, 10..=12) {
            if let &[x, y] = args {
                let a = self.known[x];
                let b = self.known[y];
                let identity = if op == 12 { Known::One } else { Known::Zero };
                if b == identity || (op == 12 && a == Known::Zero) {
                    self.simplified += 1;
                    return Ok(x);
                }
                if (op != 11 && a == identity) || (op == 12 && b == Known::Zero) {
                    self.simplified += 1;
                    return Ok(y);
                }
            }
        }
        // Only share pure scalar operations. MOV allocates a mutable copy,
        // and two INPUT instructions must always consume distinct arguments.
        let key = match (self.optimize, op, args) {
            (true, 10 | 12 | 15, &[x, y]) => Some(Key::Operation(op, x.min(y), x.max(y))),
            (true, 10..=19, &[x, y]) => Some(Key::Operation(op, x, y)),
            (true, 20, &[x]) => Some(Key::Operation(op, x, 0)),
            _ => None,
        };
        if let Some(reg) = key.as_ref().and_then(|k| self.lookup(k)) {
            return Ok(reg);
        }
        let dst = self.fresh();
        match args {
            [] => self.emit(loc, op, &[dst])?,
            &[x] => self.emit(loc, op, &[dst, x])?,
            &[x, y] => self.emit(loc, op, &[dst, x, y])?,
            _ => return Err(loc.err("invalid value operands")),
        };
        if let Some(key) = key {
            self.scopes.last_mut().unwrap().insert(key, dst);
        }
        Ok(dst)
    }

    /// Keep the original entry for iteration one. Retarget only the back edge.
    /// The first execution (and any possible trap) stays after the empty guard.
    /// No reads, writes to an accumulator, or control effects can be skipped.
    pub fn repeat_from(&self, head: usize, index: usize) -> usize {
        let body = &self.rows[head..];
        let mut writes = HashMap::<usize, usize>::new();
        writes.insert(index, 1);
        for row in body {
            let n = &row.node;
            if n.roles().first() == Some(&b'd') || matches!(n.op, 1 | 2) {
                *writes.entry(n.arg[0] as usize).or_default() += 1;
            }
        }
        let mut candidate = head;
        let mut prefix = head;
        for row in body {
            let n = &row.node;
            let dst = n.arg[0] as usize;
            if !matches!(n.op, 5 | 10..=20)
                || writes.get(&dst) != Some(&1)
                || n.roles()
                    .iter()
                    .zip(n.arg)
                    .any(|(&role, r)| role == b'r' && writes.contains_key(&(r as usize)))
            {
                break;
            }
            writes.remove(&dst);
            prefix += 1;
            // A constant-only prefix is worthwhile if removing it exposes a
            // straight-line arithmetic loop to the execution engine.
            if n.op != 5 {
                candidate = prefix;
            }
        }
        if prefix > head
            && self
                .rows
                .get(prefix)
                .is_some_and(|row| matches!(row.node.op, 6 | 10..=13))
        {
            prefix
        } else {
            candidate
        }
    }

    fn allocate(&self) -> Result<(Vec<u32>, usize), String> {
        let mut first = vec![usize::MAX; self.known.len()];
        let mut last = vec![0; first.len()];
        let mut order = Vec::new();
        let mut loops: Vec<(usize, usize)> = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            while loops.last().is_some_and(|&(_, end)| end < i) {
                loops.pop();
            }
            if let Some(&tail) = self.loops.get(&i) {
                loops.push((i, tail));
            }
            for (&role, operand) in row.node.roles().iter().zip(row.node.arg) {
                if !matches!(role, b'r' | b'd') {
                    continue;
                }
                let v = operand as usize;
                if v >= first.len() {
                    return Err(self.origins[i].loc.err("unknown virtual register"));
                }
                // An accumulator may be reserved before earlier values are
                // emitted. Match the reference's first-use order exactly.
                if first[v] == usize::MAX {
                    first[v] = i;
                    order.push(v);
                }
                // A value defined outside a loop must survive its back edge.
                // For nested loops extend through the outermost such loop.
                let k = loops.partition_point(|&(head, _)| head <= first[v]);
                let end = loops.get(k).map_or(i, |&(_, tail)| tail);
                last[v] = last[v].max(end);
            }
        }
        let mut free: BinaryHeap<_> = (0u32..256).map(Reverse).collect();
        let mut active: BinaryHeap<Reverse<(usize, u32)>> = BinaryHeap::new();
        let mut assigned = vec![0; first.len()];
        let mut peak = 0;
        for v in order {
            let start = first[v];
            while let Some(&Reverse((end, reg))) = active.peek() {
                if end >= start {
                    break;
                }
                active.pop();
                free.push(Reverse(reg));
            }
            let Some(Reverse(reg)) = free.pop() else {
                return Err(self.origins[start].loc.err(
                    "register pressure exceeds 256 live values, split the expression or reduce array size",
                ));
            };
            assigned[v] = reg;
            active.push(Reverse((last[v], reg)));
            peak = peak.max(active.len());
        }
        Ok((assigned, peak))
    }

    pub fn finish(mut self, site: Loc) -> Result<(Program, Vec<Origin>, usize), String> {
        self.emit(site, 0, &[])?;
        let (regs, peak) = self.allocate()?;
        let mut nodes = HashMap::with_capacity(self.rows.len());
        for (i, row) in self.rows.into_iter().enumerate() {
            let mut node = row.node;
            let roles = node.roles();
            if row.supplied + 1 == roles.len() && roles.last() == Some(&b'e') {
                node.arg[row.supplied] = (i + 1) as u32;
            } else if row.supplied != roles.len() {
                return Err(self.origins[i].loc.err("incomplete instruction"));
            }
            for (&role, field) in roles.iter().zip(&mut node.arg) {
                if matches!(role, b'r' | b'd') {
                    *field = regs[*field as usize];
                }
            }
            nodes.insert(i as u32, node);
        }
        let program = Program::from_nodes(0, nodes).map_err(|msg| site.err(msg))?;
        Ok((program, self.origins, peak))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const L: Loc = Loc { line: 2, col: 1 };

    #[test]
    fn sharing_is_scoped_and_keeps_effects() -> Result<(), String> {
        let mut b = Builder::new(true);
        let x = b.value(L, 7, &[])?;
        let y = b.value(L, 7, &[])?;
        let zero = b.constant(L, 0.into())?;
        assert_ne!(x, y);
        assert_eq!(b.value(L, 12, &[x, zero])?, zero);
        assert_eq!(b.value(L, 11, &[x, zero])?, x);
        assert_ne!(b.value(L, 11, &[zero, x])?, x);
        let product = b.value(L, 12, &[x, y])?;
        b.enter();
        assert_eq!(b.value(L, 12, &[y, x])?, product);
        let local = b.value(L, 13, &[x, y])?;
        b.leave();
        assert_ne!(b.value(L, 13, &[x, y])?, local);
        assert_ne!(b.value(L, 6, &[x])?, b.value(L, 6, &[x])?);
        assert_eq!((b.shared, b.simplified), (1, 2));
        Ok(())
    }

    #[test]
    fn loop_matches_existing_square_sum_graph() -> Result<(), String> {
        let mut b = Builder::new(true);
        let n = b.value(L, 7, &[])?;
        let one = b.constant(L, 1.into())?;
        let acc = b.fresh();
        b.init(L, acc, 0.into())?;
        let i = b.value(L, 6, &[one])?;
        let empty = b.value(L, 16, &[n, i])?;
        let skip = b.emit(L, 4, &[empty])?;
        let head = b.here();
        b.enter();
        b.calls.push(4);
        let term = b.value(L, 12, &[i, i])?;
        b.calls.pop();
        b.emit(L, 10, &[acc, acc, term])?;
        let more = b.value(L, 16, &[i, n])?;
        let branch = b.emit(L, 4, &[more])?;
        let tail = b.emit(L, 1, &[i, head])?;
        b.loops.insert(head, tail);
        b.leave();
        b.edges(skip, &[b.here(), head]);
        b.edges(branch, &[tail, b.here()]);
        b.emit(L, 8, &[acc])?;
        let (program, origins, peak) = b.finish(L)?;
        let expected = Program::decode(include_bytes!("../../readable/energy.nsb"))?;
        assert_eq!(peak, 4);
        assert_eq!(origins[head].calls, [4]);
        assert_eq!(origins.len(), program.len());
        assert_eq!(program.len(), expected.len());
        for (&id, node) in &program.nodes {
            assert_eq!(node.words(id), expected.nodes[&id].words(id));
        }
        Ok(())
    }

    #[test]
    fn pressure_tracks_live_values_instead_of_total_count() -> Result<(), String> {
        for n in [256, 257] {
            let mut b = Builder::new(false);
            for _ in 0..n {
                b.value(L, 7, &[])?;
            }
            for i in 0..n {
                b.emit(L, 8, &[i])?;
            }
            let result = b.finish(L);
            if n == 256 {
                assert_eq!(result?.2, 256);
            } else {
                assert!(result.unwrap_err().contains("register pressure"));
            }
        }
        Ok(())
    }

    #[test]
    fn nested_back_edges_extend_only_the_values_they_need() -> Result<(), String> {
        let mut b = Builder::new(true);
        let invariant = b.value(L, 7, &[])?;
        let outer = b.here();
        let current = b.value(L, 7, &[])?;
        let inner = b.here();
        b.emit(L, 8, &[invariant])?;
        let back = b.emit(L, 4, &[current, inner])?;
        b.loops.insert(inner, back);
        let next = b.value(L, 7, &[])?;
        let back = b.emit(L, 4, &[next, outer])?;
        b.loops.insert(outer, back);
        let (program, _, peak) = b.finish(L)?;
        // The per-iteration input dies at the inner exit. The invariant must
        // still be readable in the next iteration of the enclosing loop.
        assert_eq!(peak, 2);
        assert_eq!(program.nodes[&0].arg[0], 0);
        assert_eq!(program.nodes[&1].arg[0], 1);
        assert_eq!(program.nodes[&4].arg[0], 1);
        Ok(())
    }
}
