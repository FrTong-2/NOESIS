//! Predecoded execution for integer-only NSB. Unsupported operations and
//! exceptional states decline the entire run, never exposing partial output.
//! No VM state, guest mutation or I/O escapes this speculative execution.
use super::{Limits, Program};
use num_traits::ToPrimitive;
use std::collections::HashMap;

type Registers = [i64; 256];
const LOOP: u8 = 255; // internal only, never accepted by the NSB decoder

#[derive(Clone, Copy)]
struct Word {
    op: u8,
    d: u8,
    x: u8,
    y: u8,
    next: u16,
    alt: u16,
    imm: i64,
}

impl Word {
    #[inline(always)]
    fn arithmetic(self, op: u8, regs: &mut Registers) -> Option<()> {
        let x = regs[self.x as usize];
        let y = regs[self.y as usize];
        regs[self.d as usize] = match op {
            6 => x,
            10 => x.checked_add(y)?,
            11 => x.checked_sub(y)?,
            12 => x.checked_mul(y)?,
            _ => return None,
        };
        Some(())
    }
}

/// Fuse a short straight-line integer body followed by LT/BR/INC. No
/// restriction on numbering, accumulator layout or initial values. Only the
/// head is replaced; direct jumps into an interior node remain legal.
struct Loop {
    body: [Word; 3],
    len: usize,
    test: Word,
    exit: u16,
}

impl Loop {
    fn detect(code: &[Word], start: usize) -> Option<Self> {
        let mut pc = start;
        let mut body = [code[start]; 3];
        let mut len = 0;
        while len < body.len() && matches!(code[pc].op, 6 | 10..=12) {
            body[len] = code[pc];
            pc = code[pc].next as usize;
            len += 1;
        }
        let test = code[pc];
        if len == 0 || test.op != 16 {
            return None;
        }
        let branch = code[test.next as usize];
        let inc = code[branch.next as usize];
        if branch.op != 4
            || branch.d != test.d
            || inc.op != 1
            || inc.d != test.x
            || inc.next as usize != start
        {
            return None;
        }
        // The loop count is invariant only if the body and predicate cannot
        // overwrite the induction variable or bound. Temp aliasing is fine.
        if test.x == test.y
            || body[..len]
                .iter()
                .chain([&test])
                .any(|w| w.d == test.x || w.d == test.y)
        {
            return None;
        }
        Some(Self {
            body,
            len,
            test,
            exit: branch.alt,
        })
    }

    fn execute(&self, regs: &mut Registers, fuel: &mut u64) -> Option<()> {
        let i = regs[self.test.x as usize];
        let bound = regs[self.test.y as usize];
        // Even if entered out of range, the first body executes before LT.
        let repeats = if i < bound { i.abs_diff(bound) } else { 0 };
        let stride = self.len as u64 + 3;
        let cost = repeats.checked_mul(stride)?.checked_add(stride - 1)?;
        *fuel = fuel.checked_sub(cost)?;
        // Specialize dispatch by instruction class only. The actual operand
        // registers and iteration counts are still determined by the guest.
        match self.body[0].op {
            6 => self.dispatch::<6>(regs, repeats),
            10 => self.dispatch::<10>(regs, repeats),
            11 => self.dispatch::<11>(regs, repeats),
            12 => self.dispatch::<12>(regs, repeats),
            _ => None,
        }
    }

    #[inline(always)]
    fn dispatch<const FIRST: u8>(&self, r: &mut Registers, repeats: u64) -> Option<()> {
        match self.len {
            1 => self.run::<FIRST, 1>(r, repeats),
            2 => self.run::<FIRST, 2>(r, repeats),
            3 => self.run::<FIRST, 3>(r, repeats),
            _ => None,
        }
    }

    #[inline(always)]
    fn run<const FIRST: u8, const LEN: usize>(
        &self,
        r: &mut Registers,
        mut repeats: u64,
    ) -> Option<()> {
        let index = self.test.x as usize;
        let flag = self.test.d as usize;
        loop {
            self.body[0].arithmetic(FIRST, r)?;
            for item in &self.body[1..LEN] {
                item.arithmetic(item.op, r)?;
            }
            // The LT result can be observed both on the back edge and at exit.
            r[flag] = i64::from(repeats != 0);
            if repeats == 0 {
                return Some(());
            }
            r[index] = r[index].checked_add(1)?;
            repeats -= 1;
        }
    }
}

/// Reusable, dense, checked i64 specialization of a validated graph. Pass
/// inputs by value through a slice; outputs borrow a private reusable buffer.
pub struct FastProgram {
    code: Vec<Word>,
    entry: u16,
    loops: Vec<Loop>,
    regs: Registers,
    written_prefix: usize,
    output: Vec<i64>,
    max_bytes: usize,
    steps: u64,
}

impl FastProgram {
    /// Returns None for unsupported graphs, including BYTE, memory, stack and
    /// code mutation. Programs may have sparse or nonmonotonic successors.
    pub fn compile(program: &Program) -> Option<Self> {
        let mut ids: Vec<_> = program.nodes.keys().copied().collect();
        ids.sort_unstable();
        let indices: HashMap<u32, u16> = ids
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, i as u16))
            .collect(); // NSB ≤ 65,536 nodes
        let mut code = Vec::with_capacity(ids.len());
        for id in ids {
            let node = &program.nodes[&id];
            let [d, x, y, z] = node.arg;
            let (next, alt) = match node.op {
                0 => (0, 0),
                1 | 7 | 8 => (indices[&x], 0),
                2 | 4 => (indices[&x], indices[&y]),
                3 => (indices[&d], 0),
                5 | 6 | 20 => (indices[&y], 0),
                10..=19 => (indices[&z], 0),
                _ => return None,
            };
            // Only register operands are ever read via d, x and y. Every
            // branch target has already been translated separately.
            code.push(Word {
                op: node.op,
                d: d as u8,
                x: x as u8,
                y: y as u8,
                next,
                alt,
                imm: node.immediate.to_i64()?,
            });
        }
        let mut loops = Vec::new();
        for pc in 0..code.len() {
            if let Some(plan) = Loop::detect(&code, pc) {
                code[pc].op = LOOP;
                code[pc].imm = loops.len() as i64;
                code[pc].next = plan.exit;
                loops.push(plan);
            }
        }
        Some(Self {
            code,
            entry: indices[&program.entry],
            loops,
            regs: [0; 256],
            written_prefix: program.writes.last().map_or(0, |i| i + 1),
            output: Vec::new(),
            max_bytes: Limits::default().output,
            steps: 0,
        })
    }

    /// Completed logical NSB nodes, including HALT. Zero on decline.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// Execute with default non-step limits. None means "retry in Machine"
    /// (e.g. overflow, trap or insufficient fuel), never a guest result.
    pub fn run(&mut self, inputs: &[i64], steps: u64) -> Option<&[i64]> {
        self.steps = 0;
        self.output.clear();
        self.regs[..self.written_prefix].fill(0);
        let mut remaining = steps;
        let mut pc = self.entry;
        let mut cursor = 0;
        let mut exact_bytes = 0;
        let regs = &mut self.regs;
        loop {
            let w = self.code[pc as usize];
            pc = w.next;
            if w.op == LOOP {
                self.loops[w.imm as usize].execute(regs, &mut remaining)?;
                continue;
            }
            remaining = remaining.checked_sub(1)?;
            let (d, x, y) = (w.d as usize, w.x as usize, w.y as usize);
            match w.op {
                0 => {
                    self.steps = steps - remaining;
                    return Some(&self.output);
                }
                1 => regs[d] = regs[d].checked_add(1)?,
                2 => {
                    if regs[d] < 0 {
                        return None;
                    }
                    if regs[d] > 0 {
                        regs[d] -= 1;
                        pc = w.alt;
                    }
                }
                3 => (),
                4 => {
                    if regs[d] == 0 {
                        pc = w.alt;
                    }
                }
                5 => regs[d] = w.imm,
                6 | 10..=12 => w.arithmetic(w.op, regs)?,
                7 => {
                    regs[d] = *inputs.get(cursor)?;
                    cursor += 1;
                }
                8 => {
                    self.output.push(regs[d]);
                    // Every signed decimal i64 including LF fits in 21 bytes.
                    // Only unusually large streams need exact digit counting.
                    if self.output.len() > self.max_bytes / 21 {
                        if exact_bytes == 0 {
                            exact_bytes = self.output.iter().copied().map(decimal_bytes).sum();
                        } else {
                            exact_bytes += decimal_bytes(regs[d]);
                        }
                        if exact_bytes > self.max_bytes {
                            return None;
                        }
                    }
                }
                13 | 14 => {
                    let (a, b) = (regs[x], regs[y]);
                    let q = a.checked_div(b)?;
                    let rem = a.checked_rem(b)?;
                    let floor = rem != 0 && (rem < 0) != (b < 0);
                    regs[d] = if w.op == 13 {
                        q.checked_sub(i64::from(floor))?
                    } else if floor {
                        rem.checked_add(b)?
                    } else {
                        rem
                    };
                }
                15 => regs[d] = i64::from(regs[x] == regs[y]),
                16 => regs[d] = i64::from(regs[x] < regs[y]),
                17 => regs[d] = regs[x] & regs[y],
                18 => regs[d] = regs[x] | regs[y],
                19 => regs[d] = regs[x] ^ regs[y],
                20 => regs[d] = i64::from(regs[x] == 0),
                _ => return None,
            }
        }
    }
}

fn decimal_bytes(n: i64) -> usize {
    n.unsigned_abs().checked_ilog10().unwrap_or(0) as usize + 2 + usize::from(n < 0)
}
