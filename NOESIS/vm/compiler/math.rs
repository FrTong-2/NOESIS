//! Shape-specialized algebra, lowered entirely to ordinary NSB arithmetic.
//! Dimensions and literal exponents are static. Entries can come from input.
use super::*;

fn square(v: &Value, l: Loc) -> Res<usize> {
    match v.dims(l)? {
        &[n, m] if n == m => Ok(n),
        _ => Err(l.err("expected a square matrix")),
    }
}

impl Compiler<'_> {
    pub(super) fn power(
        &mut self,
        l: Loc,
        mut base: Value,
        mut k: u32,
        matrix: bool,
    ) -> Res<Value> {
        let dims = base.dims(l)?;
        let n = if matrix { square(&base, l)? } else { 0 };
        // The base has been fully evaluated even when k is zero.
        if k == 0 {
            self.charge(l, base.regs.len())?;
            let mut regs = Vec::with_capacity(base.regs.len());
            for i in 0..base.regs.len() {
                let one = !matrix || i / n == i % n;
                regs.push(self.b.constant(l, u32::from(one).into())?);
            }
            return Ok(Value::array(dims.to_vec(), regs));
        }
        let mut acc = None;
        while k > 0 {
            if k & 1 == 1 {
                acc = Some(match acc {
                    None => base.clone(),
                    Some(a) if matrix => self.matmul(l, a, base.clone())?,
                    Some(a) => self.binary(l, "*", a, base.clone())?,
                });
            }
            k >>= 1;
            if k > 0 {
                base = if matrix {
                    self.matmul(l, base.clone(), base)?
                } else {
                    self.binary(l, "*", base.clone(), base)?
                };
            }
        }
        Ok(acc.unwrap())
    }

    pub(super) fn math(&mut self, l: Loc, name: &str, args: Vec<Value>) -> Res<Value> {
        let a = &args[0];
        let dims = a.dims(l)?;
        let mut acc = None;
        match name {
            "poly" => {
                if dims.len() != 1 {
                    return Err(
                        l.err("poly expects a vector of coefficients, highest degree first")
                    );
                }
                let x = args[1].single(l)?;
                self.charge(l, 2 * a.regs.len())?;
                // Horner order fixes intermediate overflow behaviour.
                for &coefficient in &a.regs {
                    let r = if let Some(s) = acc {
                        let product = self.b.value(l, 12, &[s, x])?;
                        self.b.value(l, 10, &[product, coefficient])?
                    } else {
                        coefficient
                    };
                    acc = Some(r);
                }
            }
            "outer" => {
                let other = &args[1];
                if dims.len() != 1 || other.dims(l)?.len() != 1 {
                    return Err(l.err("outer expects two vectors"));
                }
                let (m, n) = (a.regs.len(), other.regs.len());
                if m * n > MAX_STATIC {
                    return Err(l.err("outer product too large"));
                }
                self.charge(l, m * n)?;
                let mut regs = Vec::with_capacity(m * n);
                for &x in &a.regs {
                    for &y in &other.regs {
                        regs.push(self.b.value(l, 12, &[x, y])?);
                    }
                }
                return Ok(Value::array(vec![m, n], regs));
            }
            "sumsq" => {
                self.charge(l, 2 * a.regs.len())?;
                for &x in &a.regs {
                    let term = self.b.value(l, 12, &[x, x])?;
                    acc = Some(if let Some(s) = acc {
                        self.b.value(l, 10, &[s, term])?
                    } else {
                        term
                    });
                }
            }
            "trace" => {
                let n = square(a, l)?;
                self.charge(l, n)?;
                for i in 0..n {
                    let x = a.regs[i * n + i];
                    acc = Some(if let Some(s) = acc {
                        self.b.value(l, 10, &[s, x])?
                    } else {
                        x
                    });
                }
            }
            "det" => return self.determinant(l, a, square(a, l)?),
            _ => return Err(l.err("unknown math function")),
        }
        Ok(Value::scalar(if let Some(s) = acc {
            s
        } else {
            self.b.constant(l, 0.into())?
        }))
    }

    // For a column set S, D[S] is the determinant on the last |S| rows.
    // Expand the first row of this minor. Every smaller suffix minor is
    // computed once and reused, with no division or nonzero pivot assumption.
    fn determinant(&mut self, l: Loc, a: &Value, n: usize) -> Res<Value> {
        if n > 8 {
            return Err(l.err("det supports square matrices of order up to 8"));
        }
        if n == 0 {
            return Ok(Value::scalar(self.b.constant(l, 1.into())?));
        }
        let size = 1usize << n;
        self.charge(l, n * size)?;
        let mut minors = vec![0; size];
        for order in 1..=n {
            let row = n - order;
            for mask in 1..size {
                if mask.count_ones() as usize != order {
                    continue;
                }
                let mut cols = mask;
                let mut acc = None;
                let mut add = true;
                while cols != 0 {
                    let col = cols.trailing_zeros() as usize;
                    let x = a.regs[row * n + col];
                    let term = if order == 1 {
                        x
                    } else {
                        self.b.value(l, 12, &[x, minors[mask ^ (1 << col)]])?
                    };
                    acc = Some(if let Some(s) = acc {
                        self.b.value(l, if add { 10 } else { 11 }, &[s, term])?
                    } else {
                        term
                    });
                    add = !add;
                    cols &= cols - 1;
                }
                minors[mask] = acc.unwrap();
            }
        }
        Ok(Value::scalar(minors[size - 1]))
    }
}
