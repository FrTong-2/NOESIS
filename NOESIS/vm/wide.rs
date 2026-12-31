//! Speculative integer execution at the default NVM limits. A decline
//! discards the entire attempt, including any bytes already formatted.
use crate::{Limits, Program, MAX_BITS};
use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_traits::{One, ToPrimitive, Zero};
use std::collections::HashMap;

// Return k for |n| = 2^k. Zero has no trailing one bit.
fn binary_scale(n: &BigInt) -> Option<u64> {
    let k = n.trailing_zeros()?;
    (k + 1 == n.bits()).then_some(k)
}

fn scaled(n: &BigInt, factor: &BigInt, k: u64) -> BigInt {
    let product = n << k;
    if factor.sign() == Sign::Minus {
        -product
    } else {
        product
    }
}

#[derive(Clone, Copy)]
struct Word {
    op: u8,
    d: u8,
    x: u8,
    y: u8,
    next: u16,
    alt: u16,
    consume_x: bool,
}

impl Word {
    // A scratch destination permits arbitrary aliasing, including x == y == d.
    #[inline]
    fn arithmetic(self, r: &mut [BigInt], tmp: &mut BigInt) -> Option<()> {
        let (d, x, y) = (self.d as usize, self.x as usize, self.y as usize);
        match self.op {
            6 => {
                if self.consume_x {
                    r.swap(d, x);
                } else if d != x {
                    let [dst, src] = r.get_disjoint_mut([d, x]).unwrap();
                    dst.clone_from(src);
                }
                return Some(());
            }
            10 | 11 if self.consume_x => {
                let [a, b] = r.get_disjoint_mut([x, y]).unwrap();
                if self.op == 10 {
                    *a += &*b;
                } else {
                    *a -= &*b;
                }
                if a.bits() > MAX_BITS {
                    return None;
                }
                r.swap(d, x);
                return Some(());
            }
            10 | 11 => {
                tmp.clone_from(&r[x]);
                if self.op == 10 {
                    *tmp += &r[y];
                } else {
                    *tmp -= &r[y];
                }
            }
            12 => {
                // An invariant or index that fits a limb can multiply the
                // accumulator directly. Preserve both old values if aliased.
                if let Some(factor) = r[y].to_u64() {
                    if self.consume_x || d == x {
                        r[x] *= factor;
                        if r[x].bits() > MAX_BITS {
                            return None;
                        }
                        r.swap(x, d);
                        return Some(());
                    }
                    tmp.clone_from(&r[x]);
                    *tmp *= factor;
                } else if let Some(factor) = r[x].to_u64() {
                    tmp.clone_from(&r[y]);
                    *tmp *= factor;
                } else if let Some(k) = binary_scale(&r[y]) {
                    *tmp = scaled(&r[x], &r[y], k);
                } else if let Some(k) = binary_scale(&r[x]) {
                    *tmp = scaled(&r[y], &r[x], k);
                } else if let Some(k) = r[y].to_i64() {
                    tmp.clone_from(&r[x]);
                    *tmp *= k;
                } else if let Some(k) = r[x].to_i64() {
                    tmp.clone_from(&r[y]);
                    *tmp *= k;
                } else {
                    *tmp = &r[x] * &r[y];
                }
            }
            13 => {
                if r[y].is_zero() {
                    return None;
                }
                // Unsigned scalar division agrees with floor division only
                // on this sign domain. Reuse the numerator's allocation.
                r[d] = match (r[x].sign(), r[y].to_u32()) {
                    (Sign::Plus | Sign::NoSign, Some(k)) if self.consume_x || d == x => {
                        std::mem::take(&mut r[x]) / k
                    }
                    (Sign::Plus | Sign::NoSign, Some(k)) => &r[x] / k,
                    _ if r[x].magnitude() < r[y].magnitude() => {
                        if r[x].is_zero() || r[x].sign() == r[y].sign() {
                            BigInt::ZERO
                        } else {
                            (-1).into()
                        }
                    }
                    // Arithmetic right shift rounds toward minus infinity.
                    // A negative divisor must negate the dividend FIRST.
                    _ => match binary_scale(&r[y]) {
                        Some(k) if r[y].sign() == Sign::Minus => -&r[x] >> k,
                        Some(k) => &r[x] >> k,
                        None => r[x].div_floor(&r[y]),
                    },
                };
                return Some(());
            }
            _ => return None,
        }
        if tmp.bits() > MAX_BITS {
            return None;
        }
        std::mem::swap(&mut r[d], tmp);
        Some(())
    }

    #[inline(always)]
    fn narrow(self, r: &mut [i128; 256]) -> Option<()> {
        let (x, y) = (r[self.x as usize], r[self.y as usize]);
        r[self.d as usize] = match self.op {
            6 => x,
            10 => x.checked_add(y)?,
            11 => x.checked_sub(y)?,
            12 => x.checked_mul(y)?,
            13 => {
                let q = x.checked_div(y)?;
                let rem = x.checked_rem(y)?;
                q.checked_sub(i128::from(rem != 0 && (rem < 0) != (y < 0)))?
            }
            _ => return None,
        };
        Some(())
    }
}

const LOOP: u8 = 255;

// Arithmetic followed by LT / BR / INC. As in FastProgram, only the head
// changes. Other predecessors can still jump into the middle of the loop.
struct Counted {
    body: Vec<Word>,
    test: Word,
    active: Vec<usize>,
    reads_index: bool,
    reads_flag: bool,
    exit: u16,
}

impl Counted {
    fn detect(code: &[Word], start: usize) -> Option<Self> {
        let mut pc = start;
        let mut body = Vec::new();
        while matches!(code[pc].op, 6 | 10..=13) && body.len() < 16 {
            body.push(code[pc]);
            pc = code[pc].next as usize;
        }
        let test = code[pc];
        let branch = code[test.next as usize];
        let inc = code[branch.next as usize];
        if body.is_empty()
            || test.op != 16
            || branch.op != 4
            || branch.d != test.d
            || inc.op != 1
            || inc.d != test.x
            || inc.next as usize != start
            || test.x == test.y
            || body
                .iter()
                .chain([&test])
                .any(|w| w.d == test.x || w.d == test.y)
        {
            return None;
        }
        let mut active = vec![test.d as usize, test.x as usize];
        let mut reads_index = false;
        let mut reads_flag = false;
        let mut wrote_flag = false;
        for w in &body {
            active.extend([w.d as usize, w.x as usize]);
            if w.op != 6 {
                active.push(w.y as usize);
            }
            let reads = |i| w.x == i || (w.op != 6 && w.y == i);
            reads_index |= reads(test.x);
            reads_flag |= !wrote_flag && reads(test.d);
            wrote_flag |= w.d == test.d;
        }
        active.sort_unstable();
        active.dedup();
        // At the back edge only LT's destination is certainly dead. Walking
        // backward, reuse the storage of any operand overwritten before its
        // next use. Such swaps affect only the BigInt suffix of the loop.
        let mut dead = [false; 256];
        dead[test.d as usize] = true;
        for w in body.iter_mut().rev() {
            dead[w.d as usize] = true;
            if matches!(w.op, 10 | 12) && !dead[w.x as usize] && dead[w.y as usize] {
                std::mem::swap(&mut w.x, &mut w.y);
            }
            w.consume_x = dead[w.x as usize] && (w.op == 6 || w.x != w.y);
            dead[w.x as usize] = false;
            if w.op != 6 {
                dead[w.y as usize] = false;
            }
        }
        Some(Self {
            body,
            test,
            active,
            reads_index,
            reads_flag,
            exit: branch.alt,
        })
    }

    fn execute(&self, r: &mut [BigInt], tmp: &mut BigInt, fuel: &mut u64) -> Option<()> {
        let (index, bound, flag) = (
            self.test.x as usize,
            self.test.y as usize,
            self.test.d as usize,
        );
        // The first body always runs. Every back edge adds exactly one INC.
        let mut more = if r[index] < r[bound] {
            (&r[bound] - &r[index]).to_u64()?
        } else {
            0
        };
        let stride = self.body.len() as u64 + 3;
        *fuel = fuel.checked_sub(more.checked_mul(stride)?.checked_add(stride - 1)?)?;
        let mut first = 0;
        if more != 0 {
            // Start in native checked i128 if possible. On overflow materialize
            // exactly the completed prefix and resume at the failing operation.
            let mut small = [0i128; 256];
            if self.active.iter().all(|&i| {
                if let Some(n) = r[i].to_i128() {
                    small[i] = n;
                    true
                } else {
                    false
                }
            }) {
                'native: loop {
                    for (j, w) in self.body.iter().enumerate() {
                        if w.narrow(&mut small).is_none() {
                            first = j;
                            break 'native;
                        }
                    }
                    if more == 0 {
                        first = self.body.len();
                        break;
                    }
                    if self.reads_flag {
                        small[flag] = 1;
                    }
                    if self.reads_index {
                        let Some(n) = small[index].checked_add(1) else {
                            first = self.body.len();
                            break;
                        };
                        small[index] = n;
                    }
                    more -= 1;
                }
                for &i in &self.active {
                    r[i] = small[i].into();
                }
            }
            if !self.reads_index {
                r[index] = r[bound].clone();
            }
        }
        loop {
            for &w in &self.body[first..] {
                w.arithmetic(r, tmp)?;
            }
            if more == 0 {
                r[flag].set_zero();
                return Some(());
            }
            if self.reads_flag {
                r[flag].set_one();
            }
            if self.reads_index {
                r[index] += 1u32;
            }
            first = 0;
            more -= 1;
        }
    }
}

/// Reusable integer-only NSB execution, with decimal output borrowed until
/// the next call. Use Machine for tracing, custom non-step limits or traps.
pub struct WideProgram {
    entry: u16,
    code: Vec<Word>,
    literals: Vec<BigInt>,
    loops: Vec<Counted>,
    writes: Vec<usize>,
    regs: Vec<BigInt>,
    tmp: BigInt,
    output: Vec<u8>,
    steps: u64,
}

impl WideProgram {
    pub fn compile(program: &Program) -> Option<Self> {
        let nodes: Vec<_> = program.nodes.iter().collect();
        let ids: HashMap<_, _> = nodes
            .iter()
            .enumerate()
            .map(|(i, &(&id, _))| (id, i as u16))
            .collect();
        let mut code = Vec::with_capacity(ids.len());
        let mut literals = Vec::new();
        for (_, n) in nodes {
            let [d, x, y, z] = n.arg;
            let (next, alt) = match n.op {
                0 => (0, 0),
                1 | 7 | 8 => (ids[&x], 0),
                2 | 4 => (ids[&x], ids[&y]),
                3 => (ids[&d], 0),
                5 => {
                    literals.push(n.immediate.clone());
                    (ids[&y], (literals.len() - 1) as u16)
                }
                6 | 20 => (ids[&y], 0),
                10..=19 => (ids[&z], 0),
                _ => return None,
            };
            code.push(Word {
                op: n.op,
                d: d as u8,
                x: x as u8,
                y: y as u8,
                next,
                alt,
                consume_x: false,
            });
        }
        let mut loops = Vec::new();
        for pc in 0..code.len() {
            if let Some(plan) = Counted::detect(&code, pc) {
                code[pc].op = LOOP;
                code[pc].alt = loops.len() as u16;
                code[pc].next = plan.exit;
                loops.push(plan);
            }
        }
        Some(Self {
            entry: ids[&program.entry],
            code,
            literals,
            loops,
            writes: program.writes.clone(),
            regs: vec![BigInt::ZERO; 256],
            tmp: BigInt::ZERO,
            output: Vec::new(),
            steps: 0,
        })
    }

    /// Logical NSB node count, including HALT. Zero on decline.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    pub fn run(&mut self, inputs: &[BigInt], steps: u64) -> Option<&[u8]> {
        self.steps = 0;
        self.output.clear();
        if inputs.iter().any(|v| v.bits() > MAX_BITS) {
            return None;
        }
        let r = &mut self.regs;
        for &i in &self.writes {
            r[i].set_zero();
        }
        let mut inputs = inputs.iter();
        let mut fuel = steps;
        let mut pc = self.entry;
        loop {
            let w = self.code[pc as usize];
            pc = w.next;
            if w.op == LOOP {
                self.loops[w.alt as usize].execute(r, &mut self.tmp, &mut fuel)?;
                continue;
            }
            fuel = fuel.checked_sub(1)?;
            let (d, x, y) = (w.d as usize, w.x as usize, w.y as usize);
            match w.op {
                0 => {
                    self.steps = steps - fuel;
                    return Some(&self.output);
                }
                1 => {
                    r[d] += 1u32;
                    if r[d].bits() > MAX_BITS {
                        return None;
                    }
                }
                2 => match r[d].sign() {
                    Sign::Minus => return None,
                    Sign::NoSign => (),
                    Sign::Plus => {
                        r[d] -= 1u32;
                        pc = w.alt;
                    }
                },
                3 => (),
                4 => {
                    if r[d].is_zero() {
                        pc = w.alt;
                    }
                }
                5 => r[d].clone_from(&self.literals[w.alt as usize]),
                6 | 10..=13 => w.arithmetic(r, &mut self.tmp)?,
                7 => r[d].clone_from(inputs.next()?),
                8 => {
                    crate::decimal::line(&mut self.output, &r[d]);
                    if self.output.len() > Limits::default().output {
                        return None;
                    }
                }
                14 | 17..=19 => {
                    let (a, b) = (&r[x], &r[y]);
                    r[d] = match w.op {
                        14 if b.is_zero() => return None,
                        14 => a.mod_floor(b),
                        17 => a & b,
                        18 => a | b,
                        _ => a ^ b,
                    };
                    if r[d].bits() > MAX_BITS {
                        return None;
                    }
                }
                15 | 16 | 20 => {
                    let truth = match w.op {
                        15 => r[x] == r[y],
                        16 => r[x] < r[y],
                        _ => r[x].is_zero(),
                    };
                    if truth {
                        r[d].set_one()
                    } else {
                        r[d].set_zero()
                    }
                }
                _ => return None,
            }
        }
    }
}
