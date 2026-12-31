//! Independent NSB decoder and deterministic NVM execution engine.
pub mod aot;
#[cfg(target_arch = "wasm32")]
mod browser;
pub mod compiler;
pub mod debug;
pub mod decimal;
mod fast;
pub mod formats;
pub mod inspect;
pub mod toolchain;
pub mod wide;
pub use fast::FastProgram;

use num_bigint::{BigInt, BigUint};
use num_integer::Integer;
use num_traits::{One, ToPrimitive, Zero};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_NODES: usize = 65536;
const MAX_BITS: u64 = 4096;
type Result<T> = std::result::Result<T, &'static str>;

fn signatures() -> &'static Vec<&'static [u8]> {
    static TABLE: OnceLock<Vec<&[u8]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("../noesis/isa.tsv")
            .lines()
            .map(|s| s.split_once(' ').unwrap().1.trim_matches('-').as_bytes())
            .collect()
    })
}

#[derive(Clone, Debug)]
struct Node {
    op: u8,
    arg: [u32; 4],
    immediate: BigInt,
}

impl Node {
    fn new(op: u8) -> Result<Self> {
        if op as usize >= signatures().len() {
            return Err("unknown opcode");
        }
        Ok(Self {
            op,
            arg: [0; 4],
            immediate: BigInt::ZERO,
        })
    }
    fn roles(&self) -> &'static [u8] {
        signatures()[self.op as usize]
    }
    fn from_words(words: &[BigInt]) -> Result<Self> {
        let mut n = Self::new(words[0].to_u8().ok_or("invalid record")?)?;
        if words.len() != 1 + n.roles().len() {
            return Err("invalid record");
        }
        for (j, &role) in n.roles().iter().enumerate() {
            let x = &words[j + 1];
            match role {
                b'k' => n.immediate = x.clone(),
                b'e' => n.arg[j] = x.to_u32().ok_or("invalid record")?,
                _ => n.arg[j] = x.to_u8().ok_or("invalid record")? as u32,
            }
        }
        Ok(n)
    }
    fn words(&self, id: u32) -> Vec<BigInt> {
        let mut v = vec![id.into(), self.op.into()];
        for (j, &role) in self.roles().iter().enumerate() {
            v.push(if role == b'k' {
                self.immediate.clone()
            } else {
                self.arg[j].into()
            });
        }
        v
    }
    fn closed(&self, nodes: &HashMap<u32, Self>, extra: &HashMap<u32, Self>) -> bool {
        self.roles()
            .iter()
            .zip(self.arg)
            .all(|(&r, i)| r != b'e' || nodes.contains_key(&i) || extra.contains_key(&i))
    }
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn byte(&mut self) -> Result<u8> {
        let (&b, rest) = self.0.split_first().ok_or("truncated field")?;
        self.0 = rest;
        Ok(b)
    }
    fn id(&mut self) -> Result<u32> {
        let mut x = 0;
        for shift in (0..32).step_by(7) {
            let b = self.byte()?;
            if shift == 28 && b > 15 {
                return Err("id overflow");
            }
            x |= u32::from(b & 127) << shift;
            if b < 128 {
                if b == 0 && shift != 0 {
                    return Err("nonminimal id");
                }
                return Ok(x);
            }
        }
        Err("id overflow")
    }
    fn literal(&mut self) -> Result<BigInt> {
        let mut x = BigUint::ZERO;
        for shift in (0..=MAX_BITS as usize).step_by(7) {
            let b = self.byte()?;
            x |= BigUint::from(b & 127) << shift;
            if b < 128 {
                if b == 0 && shift != 0 {
                    return Err("nonminimal literal");
                }
                let odd = x.bit(0);
                let n = BigInt::from(x >> 1usize);
                let value = if odd { -n - 1 } else { n };
                if value.bits() > MAX_BITS {
                    return Err("literal overflow");
                }
                return Ok(value);
            }
        }
        Err("literal overflow")
    }
}

#[derive(Clone, Debug)]
pub struct Program {
    entry: u32,
    nodes: HashMap<u32, Node>,
    writes: Vec<usize>,
}
impl Program {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if !(20..=MAX_BYTES + 20).contains(&bytes.len()) {
            return Err("invalid size");
        }
        if &bytes[..8] != b"NSB\x1a\x01\0\0\0" {
            return Err("magic/version/flags");
        }
        let word = |start: usize| u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap());
        if word(8) as usize != bytes.len() - 20 {
            return Err("length mismatch");
        }
        let mut hash = crc32fast::Hasher::new();
        hash.update(&bytes[..16]);
        hash.update(&bytes[20..]);
        if hash.finalize() != word(16) {
            return Err("CRC mismatch");
        }
        let mut src = Reader(&bytes[20..]);
        let entry = word(12);
        let mut nodes = HashMap::new();
        let mut last = None;
        while !src.0.is_empty() {
            let id = src.id()?;
            if last.is_some_and(|i| id <= i) {
                return Err("non-increasing ID");
            }
            if nodes.len() >= MAX_NODES {
                return Err("node count");
            }
            last = Some(id);
            let mut n = Node::new(src.byte()?)?;
            for (j, &role) in n.roles().iter().enumerate() {
                match role {
                    b'k' => n.immediate = src.literal()?,
                    b'e' => n.arg[j] = src.id()?,
                    _ => n.arg[j] = src.byte()? as u32,
                }
            }
            nodes.insert(id, n);
        }
        Self::from_nodes(entry, nodes)
    }
    /// Common graph checks for NSB, NSA and the source compiler.
    pub(crate) fn from_nodes(entry: u32, nodes: HashMap<u32, Node>) -> Result<Self> {
        if nodes.len() > MAX_NODES {
            return Err("node count");
        }
        if !nodes.contains_key(&entry) {
            return Err("missing entry");
        }
        let empty = HashMap::new();
        if !nodes.values().all(|n| n.closed(&nodes, &empty)) {
            return Err("dangling edge");
        }
        // A restart only needs to clear registers that could have been written.
        let mut dirty = [false; 256];
        for node in nodes.values() {
            if node.immediate.bits() > MAX_BITS {
                return Err("literal overflow");
            }
            for (&role, x) in node.roles().iter().zip(node.arg) {
                if matches!(role, b'd' | b'r') && x > 255 {
                    return Err("register overflow");
                }
                if role == b'd' || (role == b'r' && matches!(node.op, 1 | 2)) {
                    dirty[x as usize] = true;
                }
            }
        }
        let writes = (0..256).filter(|&i| dirty[i]).collect();
        Ok(Self {
            entry,
            nodes,
            writes,
        })
    }
    pub fn entry(&self) -> u32 {
        self.entry
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct Limits {
    pub steps: u64,
    pub cells: usize,
    pub depth: usize,
    pub output: usize,
    pub bits: u64,
    pub builds: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            steps: 1_000_000,
            cells: 65536,
            depth: 4096,
            output: 1 << 20,
            bits: MAX_BITS,
            builds: 256,
        }
    }
}

#[derive(Default, Clone, Debug)]
pub struct Rights {
    pub extend: bool,
    pub replace: HashSet<u32>,
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Stats {
    pub steps: u64,
    pub peak_cells: usize,
    pub peak_depth: usize,
    pub builds: usize,
}
pub struct Machine {
    program: Program,
    // A dispatch cache for dense IDs. Literals and inspection still use the
    // canonical graph, and any successful publication invalidates the cache.
    dense: Vec<(u8, [u32; 4])>,
    pc: u32,
    reg: Vec<BigInt>,
    sum: BigInt,
    mem: HashMap<u32, BigInt>,
    stack: Vec<u32>,
    pending: HashMap<u32, Node>,
    input: Vec<BigInt>,
    cursor: usize,
    output: Vec<u8>,
    limits: Limits,
    rights: Rights,
    halted: bool,
    stats: Stats,
}
fn address(n: &BigInt) -> Result<u32> {
    n.to_u32().ok_or("address")
}

impl Machine {
    pub fn new(
        program: Program,
        input: Vec<BigInt>,
        limits: Limits,
        rights: Rights,
    ) -> Result<Self> {
        if !(1..=MAX_BITS).contains(&limits.bits) || input.iter().any(|n| n.bits() > limits.bits) {
            return Err("input or bits");
        }
        let dense = if program
            .nodes
            .keys()
            .all(|&id| (id as usize) < program.len())
        {
            (0..program.len() as u32)
                .map(|id| {
                    let n = &program.nodes[&id];
                    (n.op, n.arg)
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(Self {
            pc: program.entry,
            dense,
            program,
            input,
            limits,
            rights,
            reg: vec![BigInt::ZERO; 256],
            sum: BigInt::ZERO,
            mem: HashMap::new(),
            stack: Vec::new(),
            pending: HashMap::new(),
            cursor: 0,
            output: Vec::new(),
            halted: false,
            stats: Stats::default(),
        })
    }
    /// Reuse a static graph and reset logical state. Staged edits invalidate the write set.
    pub fn restart(&mut self, input: Vec<BigInt>) -> Result<()> {
        if self.stats.builds != 0 {
            return Err("graph was staged");
        }
        if input.iter().any(|v| v.bits() > self.limits.bits) {
            return Err("input or bits");
        }
        for &i in &self.program.writes {
            self.reg[i].set_zero();
        }
        self.input = input;
        self.cursor = 0;
        self.output.clear();
        self.mem.clear();
        self.stack.clear();
        self.halted = false;
        self.pc = self.program.entry;
        self.stats = Stats::default();
        Ok(())
    }
    pub fn pc(&self) -> u32 {
        self.pc
    }
    pub fn halted(&self) -> bool {
        self.halted
    }
    pub fn stats(&self) -> &Stats {
        &self.stats
    }
    pub fn node_count(&self) -> usize {
        self.program.len()
    }
    pub fn output(&self) -> &[u8] {
        &self.output
    }
    pub fn register(&self, i: u8) -> &BigInt {
        &self.reg[i as usize]
    }
    pub fn cell(&self, i: u32) -> BigInt {
        self.mem.get(&i).cloned().unwrap_or_default()
    }
    fn write(&mut self, i: usize, v: BigInt) -> Result<()> {
        if v.bits() > self.limits.bits {
            return Err("bits");
        }
        self.reg[i] = v;
        Ok(())
    }
    fn store(&mut self, base: u32, values: Vec<BigInt>) -> Result<()> {
        base.checked_add((values.len() - 1) as u32)
            .ok_or("address")?;
        let mut used = self.mem.len();
        for (k, v) in values.iter().enumerate() {
            if v.bits() > self.limits.bits {
                return Err("bits");
            }
            used += usize::from(!v.is_zero());
            used -= usize::from(self.mem.contains_key(&(base + k as u32)));
        }
        if used > self.limits.cells {
            return Err("cells");
        }
        for (k, v) in values.into_iter().enumerate() {
            let i = base + k as u32;
            if v.is_zero() {
                self.mem.remove(&i);
            } else {
                self.mem.insert(i, v);
            }
        }
        self.stats.peak_cells = self.stats.peak_cells.max(used);
        Ok(())
    }
    fn stage(&mut self, x: usize, y: usize) -> Result<()> {
        let size = self.reg[y]
            .to_u32()
            .filter(|n| (2..=6).contains(n))
            .ok_or("record size")?;
        let base = address(&self.reg[x])?;
        base.checked_add(size - 1).ok_or("address")?;
        let id = self.cell(base).to_u32().ok_or("invalid record")?;
        if self.pending.contains_key(&id) {
            return Err("duplicate pending");
        }
        let allowed = if self.program.nodes.contains_key(&id) {
            self.rights.replace.contains(&id)
        } else {
            self.rights.extend
        };
        if !allowed {
            return Err("permission");
        }
        if self.stats.builds >= self.limits.builds {
            return Err("builds");
        }
        let words: Vec<_> = (1..size).map(|k| self.cell(base + k)).collect();
        let n = Node::from_words(&words).map_err(|_| "invalid record")?;
        self.pending.insert(id, n);
        self.stats.builds += 1;
        Ok(())
    }
    fn publish(&mut self, target: u32) -> Result<()> {
        let nodes = &mut self.program.nodes;
        if self.pending.is_empty()
            || !(self.pending.contains_key(&target) || nodes.contains_key(&target))
        {
            return Err("publish");
        }
        let new = self
            .pending
            .keys()
            .filter(|k| !nodes.contains_key(*k))
            .count();
        if nodes.len() + new > MAX_NODES
            || !self
                .pending
                .values()
                .all(|n| n.closed(nodes, &self.pending))
        {
            return Err("invalid graph");
        }
        nodes.extend(self.pending.drain());
        self.dense.clear();
        Ok(())
    }
    /// Return the committed opcode. The caller may pause after any complete step.
    pub fn step(&mut self) -> Result<u8> {
        if self.halted {
            return Err("halted");
        }
        if self.stats.steps >= self.limits.steps {
            return Err("steps");
        }
        let (op, [a, b, c, d]) = self
            .dense
            .get(self.pc as usize)
            .copied()
            .unwrap_or_else(|| {
                let n = &self.program.nodes[&self.pc];
                (n.op, n.arg)
            });
        let (x, y, z) = (a as usize, b as usize, c as usize);
        let next = match op {
            0 => {
                self.halted = true;
                self.pc
            }
            1 => {
                // A carry needs at most one extra bit. At the limit compute
                // out of place so a fault still leaves the register intact.
                if self.reg[x].bits() < self.limits.bits {
                    self.reg[x] += 1u32;
                } else {
                    self.write(x, &self.reg[x] + 1u32)?;
                }
                b
            }
            2 => {
                if self.reg[x].sign() == num_bigint::Sign::Minus {
                    return Err("negative counter");
                }
                if self.reg[x].is_zero() {
                    b
                } else {
                    self.reg[x] -= 1;
                    c
                }
            }
            3 => a,
            4 => {
                if self.reg[x].is_zero() {
                    c
                } else {
                    b
                }
            }
            5 => {
                self.write(x, self.program.nodes[&self.pc].immediate.clone())?;
                c
            }
            6 => {
                // Preserve the destination's backing storage across moves.
                if x < y {
                    let (dst, src) = self.reg.split_at_mut(y);
                    dst[x].clone_from(&src[0]);
                } else if x > y {
                    let (src, dst) = self.reg.split_at_mut(x);
                    dst[0].clone_from(&src[y]);
                }
                c
            }
            7 => {
                self.reg[x] = self.input.get(self.cursor).ok_or("input")?.clone();
                self.cursor += 1;
                b
            }
            8 | 9 => {
                let bytes = if op == 8 {
                    format!("{}\n", self.reg[x]).into_bytes()
                } else {
                    vec![self.reg[x].to_u8().ok_or("byte")?]
                };
                if self.output.len() + bytes.len() > self.limits.output {
                    return Err("output");
                }
                self.output.extend(bytes);
                b
            }
            10 => {
                // The output can alias either operand. Keep a reusable sum
                // outside the register file until its size has been checked.
                self.sum.clone_from(&self.reg[y]);
                self.sum += &self.reg[z];
                if self.sum.bits() > self.limits.bits {
                    return Err("bits");
                }
                std::mem::swap(&mut self.reg[x], &mut self.sum);
                d
            }
            11..=14 | 17..=19 => {
                let (l, r) = (&self.reg[y], &self.reg[z]);
                if (op == 13 || op == 14) && r.is_zero() {
                    return Err("divide by zero");
                }
                let value = match op {
                    11 => l - r,
                    12 => l * r,
                    13 => l.div_floor(r),
                    14 => l.mod_floor(r),
                    17 => l & r,
                    18 => l | r,
                    _ => l ^ r,
                };
                self.write(x, value)?;
                d
            }
            15 | 16 | 20 => {
                let value = match op {
                    15 => self.reg[y] == self.reg[z],
                    16 => self.reg[y] < self.reg[z],
                    _ => self.reg[y].is_zero(),
                };
                if value {
                    self.reg[x].set_one();
                } else {
                    self.reg[x].set_zero();
                }
                if op == 20 {
                    c
                } else {
                    d
                }
            }
            21 => {
                self.reg[x] = self.cell(address(&self.reg[y])?);
                c
            }
            22 => {
                self.store(address(&self.reg[x])?, vec![self.reg[y].clone()])?;
                c
            }
            23 => {
                if self.stack.len() >= self.limits.depth {
                    return Err("depth");
                }
                self.stack.push(b);
                self.stats.peak_depth = self.stats.peak_depth.max(self.stack.len());
                a
            }
            24 => self.stack.pop().ok_or("empty stack")?,
            25 => {
                self.stage(x, y)?;
                c
            }
            26 => {
                let target = self.reg[x].to_u32().ok_or("publish")?;
                self.publish(target)?;
                target
            }
            27 => {
                let id = self.reg[y].to_u32().ok_or("unknown node")?;
                let words = self.program.nodes.get(&id).ok_or("unknown node")?.words(id);
                let size = BigInt::from(words.len());
                if size.bits() > self.limits.bits {
                    return Err("bits");
                }
                self.store(address(&self.reg[z])?, words)?;
                self.reg[x] = size;
                d
            }
            _ => return Err("unknown opcode"),
        };
        self.pc = next;
        self.stats.steps += 1;
        Ok(op)
    }
    pub fn resume(&mut self, quantum: u64) -> Result<bool> {
        for _ in 0..quantum {
            if self.halted {
                break;
            }
            self.step()?;
        }
        Ok(self.halted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_a_replacement_changes_dense_dispatch() {
        let program = Program::decode(include_bytes!("../examples/18_builder.nsb")).unwrap();
        let mut m = Machine::new(
            program,
            vec![],
            Limits::default(),
            Rights {
                extend: true,
                replace: HashSet::from([0]),
            },
        )
        .unwrap();
        assert!(m.dense.len() > 1);
        assert!(!m.resume(38).unwrap());
        // In addition to the staged extension, replace the cached entry with HALT.
        m.pending.insert(0, Node::new(0).unwrap());
        m.reg[3] = BigInt::ZERO;
        assert_eq!(m.step(), Ok(26));
        assert_eq!(m.pc(), 0);
        assert_eq!(m.step(), Ok(0));
    }

    #[test]
    fn aliased_operations_are_atomic_at_the_bit_limit() {
        let bytes = include_bytes!("../examples/02_add.nsb");
        for op in [1, 10] {
            let mut program = Program::decode(bytes).unwrap();
            let n = program.nodes.get_mut(&2).unwrap();
            n.op = op;
            n.arg = if op == 1 { [0, 3, 0, 0] } else { [0, 0, 1, 3] };
            let limits = Limits {
                bits: 3,
                ..Limits::default()
            };
            let mut m =
                Machine::new(program, vec![7.into(), 1.into()], limits, Rights::default()).unwrap();
            for _ in 0..2 {
                assert_eq!(m.resume(8), Err("bits"));
                assert_eq!(m.pc(), 2);
                assert_eq!(m.stats().steps, 2);
                assert_eq!(m.register(0), &BigInt::from(7));
            }
            m.restart(vec![(-7).into(), 1.into()]).unwrap();
            assert!(m.resume(8).unwrap());
            assert_eq!(m.register(0), &BigInt::from(-6));
        }
    }

    #[test]
    fn negative_literal_and_resume() {
        let bytes=b"NSB\x1a\x01\0\0\0\x0b\0\0\0\x50\0\0\0\x94\x64\x0f\x61\x02\x08\x00\x05\x05\x00\x50\x05\x00\x59\x02";
        let p = Program::decode(bytes).unwrap();
        let mut m = Machine::new(p, vec![], Limits::default(), Rights::default()).unwrap();
        assert!(!m.resume(1).unwrap());
        assert_eq!(*m.register(0), BigInt::from(-45));
        assert!(m.resume(10).unwrap());
        assert_eq!(m.output(), b"-45\n");
        assert_eq!(m.step(), Err("halted"));
        m.restart(vec![]).unwrap();
        assert_eq!(*m.register(0), BigInt::ZERO);
        assert!(m.output().is_empty());
        assert_eq!(m.stats().steps, 0);
        assert!(m.resume(3).unwrap());
        assert_eq!(m.output(), b"-45\n");
        for pos in 0..bytes.len() {
            let mut corrupted = bytes.to_vec();
            corrupted[pos] ^= 1;
            assert!(Program::decode(&corrupted).is_err());
        }
    }
}
