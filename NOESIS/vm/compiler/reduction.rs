//! Lower finite reductions. Dynamic domains use a back edge, never a materialized list.
use super::*;
pub(super) type Body<'a> = (&'a str, &'a Expr, Option<&'a Expr>);
struct Loop {
    index: Reg,
    end: Reg,
    skip: usize,
    head: usize,
}
impl<'a> Compiler<'a> {
    fn start_loop(&mut self, l: Loc, domain: &Value) -> Res<Loop> {
        let end = domain.regs[1];
        let index = self.b.value(l, 6, &[domain.regs[0]])?;
        let empty = self.b.value(l, 16, &[end, index])?;
        let skip = self.b.emit(l, 4, &[empty])?;
        let head = self.b.here();
        self.b.enter();
        Ok(Loop {
            index,
            end,
            skip,
            head,
        })
    }
    fn finish_loop(&mut self, l: Loc, lp: Loop) -> Res<()> {
        let repeat = if self.motion {
            self.b.repeat_from(lp.head, lp.index)
        } else {
            lp.head
        };
        self.hoisted += repeat - lp.head;
        // Compare before incrementing, even when the upper bound is the largest integer.
        let more = self.b.value(l, 16, &[lp.index, lp.end])?;
        let branch = self.b.emit(l, 4, &[more])?;
        let tail = self.b.emit(l, 1, &[lp.index, repeat])?;
        self.b.loops.insert(repeat, tail);
        self.b.leave();
        self.b.edges(lp.skip, &[self.b.here(), lp.head]);
        self.b.edges(branch, &[tail, self.b.here()]);
        Ok(())
    }
    fn term(
        &mut self,
        l: Loc,
        body: Option<Body<'a>>,
        env: &mut Env<'a>,
        r: Reg,
        identity: i32,
    ) -> Res<Reg> {
        let Some((binder, expr, filter)) = body else {
            return Ok(r);
        };
        env.push((binder, Value::scalar(r)));
        let result = if let Some(test) = filter {
            // A rejected term cannot perform input or trigger a runtime error.
            let c = self.expr(test, env)?.single(test.loc)?;
            let br = self.start_if(l, c)?;
            let selected = self.expr(expr, env)?;
            selected.single(expr.loc)?;
            let (dest, skip) = self.start_else(l, br, selected)?;
            let empty = Value::scalar(self.b.constant(l, identity.into())?);
            self.end_if(l, skip, dest, empty)?.single(l)?
        } else {
            self.expr(expr, env)?.single(expr.loc)?
        };
        env.pop();
        Ok(result)
    }
    pub(super) fn reduce(
        &mut self,
        l: Loc,
        n: &str,
        domain: Value,
        body: Option<Body<'a>>,
        env: &mut Env<'a>,
    ) -> Res<Value> {
        let dynamic = domain.shape == Shape::Interval;
        if dynamic && n == "sum" && self.b.is_one(domain.regs[0]) {
            if let Some(coeff) = self.sum_polynomial(body) {
                self.closed_sums += 1;
                if self.formulas {
                    return self.closed_sum(l, domain.regs[1], coeff, body);
                }
            }
        }
        if !dynamic && domain.dims(l)?.is_empty() {
            return Err(l.err(format!("{n} requires an array or interval")));
        }
        let short = matches!(n, "any" | "all");
        let identity = i32::from(matches!(n, "product" | "all"));
        let op = if n == "product" { 12 } else { 10 };
        let mut acc = None;
        if dynamic || short {
            let a = self.b.fresh();
            self.b.init(l, a, identity.into())?;
            acc = Some(a);
        }
        let lp = if dynamic {
            Some(self.start_loop(l, &domain)?)
        } else {
            None
        };
        let iter = if let Some(lp) = &lp {
            std::slice::from_ref(&lp.index)
        } else {
            &domain.regs[..]
        };
        self.charge(l, iter.len())?;
        if short {
            self.b.enter();
        }
        let mut exits = vec![];
        for &r in iter {
            let mut value = self.term(l, body, env, r, identity)?;
            if short || n == "count" {
                value = self.truth(l, value)?;
            }
            acc = Some(match acc {
                None => value,
                Some(a) if short => {
                    self.b.emit(l, 6, &[a, value])?;
                    exits.push(self.b.emit(l, 4, &[a])?);
                    a
                }
                Some(a) if dynamic => {
                    self.b.emit(l, op, &[a, a, value])?;
                    a
                }
                Some(a) => self.b.value(l, op, &[a, value])?,
            });
        }
        if short {
            self.b.leave();
        }
        if let Some(lp) = lp {
            self.finish_loop(l, lp)?;
        }
        for branch in exits {
            let mut targets = [self.b.here(), branch + 1];
            if n == "all" {
                targets.swap(0, 1)
            }
            self.b.edges(branch, &targets);
        }
        Ok(Value::scalar(if let Some(r) = acc {
            r
        } else {
            self.b.constant(l, identity.into())?
        }))
    }
    pub(super) fn fold(
        &mut self,
        l: Loc,
        f: Function<'a>,
        mut init: Value,
        domain: Value,
    ) -> Res<Value> {
        init.data(l)?;
        let dynamic = domain.shape == Shape::Interval;
        if !dynamic && domain.dims(l)?.is_empty() {
            return Err(l.err("fold requires an array or interval"));
        }
        if dynamic {
            for r in &mut init.regs {
                *r = self.b.value(l, 6, &[*r])?;
            }
        }
        let lp = if dynamic {
            Some(self.start_loop(l, &domain)?)
        } else {
            None
        };
        let items = if let Some(lp) = &lp {
            std::slice::from_ref(&lp.index)
        } else {
            &domain.regs[..]
        };
        for &item in items {
            self.charge(l, init.shape.cost(0))?;
            let new = self.call(l, f, vec![init.clone(), Value::scalar(item)])?;
            if new.shape != init.shape {
                return Err(
                    l.err("fold must preserve the state shape, field names and field order")
                );
            }
            if dynamic {
                self.assign(l, &init.regs, &new.regs)?;
            } else {
                init = new;
            }
        }
        if let Some(lp) = lp {
            self.finish_loop(l, lp)?;
        }
        Ok(init)
    }
    fn assign(&mut self, l: Loc, old: &[Reg], new: &[Reg]) -> Res<()> {
        // All fields see the preceding state. Snapshot only sources at risk of clobbering.
        let mut snapshots = HashMap::new();
        let mut written = HashSet::new();
        for (&d, &s) in old.iter().zip(new) {
            if written.contains(&s) && !snapshots.contains_key(&s) {
                snapshots.insert(s, self.b.value(l, 6, &[s])?);
            }
            if d != s {
                written.insert(d);
            }
        }
        for (&d, &s) in old.iter().zip(new) {
            if d != s {
                self.b.emit(l, 6, &[d, *snapshots.get(&s).unwrap_or(&s)])?;
            }
        }
        Ok(())
    }
}
