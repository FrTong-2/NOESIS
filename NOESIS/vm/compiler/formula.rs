//! Exact finite sums. No new VM instructions and no runtime pattern matching.
use super::reduction::Body;
use super::*;

// Coefficients in ascending order. Reject zero factors, cancellation and
// effects: for i >= 1 every original subtree must be bounded by the term.
type Poly = [u64; 4];
const X: Poly = [0, 1, 0, 0];

fn product(a: Poly, b: Poly) -> Option<Poly> {
    let mut out = [0u64; 4];
    for (i, x) in a.into_iter().enumerate() {
        for (j, y) in b.into_iter().enumerate() {
            if x != 0 && y != 0 {
                let c = out.get_mut(i + j)?;
                *c = c.checked_add(x.checked_mul(y)?)?;
            }
        }
    }
    Some(out)
}

fn polynomial(e: &Expr, var: &str, budget: &mut usize) -> Option<Poly> {
    *budget = budget.checked_sub(1)?;
    match &e.kind {
        Kind::Name(name) if name == var => Some(X),
        Kind::Num(n) => {
            let c = u64::try_from(n).ok()?;
            (c > 0).then_some([c, 0, 0, 0])
        }
        Kind::Binary(op, a, b) if op == "+" || op == "*" => {
            let mut p = polynomial(a, var, budget)?;
            let q = polynomial(b, var, budget)?;
            if op == "*" {
                return product(p, q);
            }
            for i in 0..4 {
                p[i] = p[i].checked_add(q[i])?;
            }
            Some(p)
        }
        Kind::Binary(op, a, b) if op == "**" => {
            let k = exponent(b).ok()?;
            if !(1..=3).contains(&k) {
                return None;
            }
            let base = polynomial(a, var, budget)?;
            (1..k).try_fold(base, |p, _| product(p, base))
        }
        _ => None,
    }
}

impl Compiler<'_> {
    pub(super) fn sum_polynomial(&self, body: Option<Body<'_>>) -> Option<Poly> {
        let Some((var, e, filter)) = body else {
            return Some(X);
        };
        if filter.is_some() {
            return None;
        }
        // Also recognize square(i) etc. Inspect the definition, never its name.
        if let Kind::Call(name, args) = &e.kind {
            let f = self.functions.get(name.as_str())?;
            if f.declared >= self.scope
                || f.params.len() != 1
                || !matches!(args.as_slice(), [Expr{kind:Kind::Name(x),..}] if x==var)
            {
                return None;
            }
            return polynomial(f.body, &f.params[0], &mut 128);
        }
        polynomial(e, var, &mut 128)
    }

    pub(super) fn closed_sum(
        &mut self,
        l: Loc,
        n: Reg,
        p: Poly,
        body: Option<Body<'_>>,
    ) -> Res<Value> {
        let one = self.b.constant(l, 1.into())?;
        let empty = self.b.value(l, 16, &[n, one])?;
        let guard = self.start_if(l, empty)?;
        let zero = self.b.constant(l, 0.into())?;
        let (dst, skip) = self.start_else(l, guard, Value::scalar(zero))?;
        // Preserve the original source location for stepping into a
        // specialized user function. The guard and join belong to sum.
        let value = if let Some((
            _,
            Expr {
                kind: Kind::Call(name, _),
                loc,
            },
            _,
        )) = body
        {
            self.b.calls.push(loc.line);
            let value = self.positive_sum(self.functions[name.as_str()].body.loc, n, p, one);
            self.b.calls.pop();
            value?
        } else {
            self.positive_sum(l, n, p, one)?
        };
        self.end_if(l, skip, dst, value)
    }

    fn positive_sum(&mut self, l: Loc, n: Reg, p: Poly, one: Reg) -> Res<Value> {
        let mut moments = [n; 4];
        if p[1..].iter().any(|&c| c != 0) {
            // Handle n=1 without even materializing 2 or 3 (custom bit limits).
            let single = self.b.value(l, 15, &[n, one])?;
            let br = self.start_if(l, single)?;
            let count = if p[2] != 0 { 2 } else { 1 };
            let (saved, jump) =
                self.start_else(l, br, Value::array(vec![count], vec![one; count]))?;
            let two = self.b.constant(l, 2.into())?;
            let odd = self.b.value(l, 14, &[n, two])?;
            let even = self.b.value(l, 10, &[n, odd])?;
            let half = self.b.value(l, 13, &[even, two])?;
            let next = self.b.value(l, 10, &[n, one])?;
            let other = self.b.value(l, 11, &[next, odd])?;
            let t = self.b.value(l, 12, &[half, other])?;
            let mut values = vec![t];
            if p[2] != 0 {
                // S2=T*(2n+1)/3. If T%3 != 0 then 3 divides 2n+1.
                // Splitting T before multiplying bounds every node by S2.
                let three = self.b.constant(l, 3.into())?;
                let twice = self.b.value(l, 10, &[n, n])?;
                let k = self.b.value(l, 10, &[twice, one])?;
                let q = self.b.value(l, 13, &[t, three])?;
                let r = self.b.value(l, 14, &[t, three])?;
                let scale = self.b.value(l, 13, &[k, three])?;
                let a = self.b.value(l, 12, &[q, k])?;
                let b = self.b.value(l, 12, &[r, scale])?;
                values.push(self.b.value(l, 10, &[a, b])?);
            }
            let sums = self.end_if(l, jump, saved, Value::array(vec![count], values))?;
            moments[1] = sums.regs[0];
            if p[2] != 0 {
                moments[2] = sums.regs[1];
            }
            if p[3] != 0 {
                moments[3] = self.b.value(l, 12, &[moments[1], moments[1]])?;
            }
        }
        let mut total = None;
        for (c, moment) in p.into_iter().zip(moments) {
            if c == 0 {
                continue;
            }
            let weight = self.b.constant(l, c.into())?;
            let term = self.b.value(l, 12, &[weight, moment])?;
            total = Some(match total {
                None => term,
                Some(prev) => self.b.value(l, 10, &[prev, term])?,
            });
        }
        Ok(Value::scalar(total.expect("positive polynomial")))
    }
}
