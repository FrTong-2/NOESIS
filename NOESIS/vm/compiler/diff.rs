//! Forward differentiation of scalar polynomials. Both components are VM
//! registers, so arithmetic, overflow checks and input order stay in NSB.
use super::*;

#[derive(Clone, Copy)]
struct Dual {
    value: Reg,
    slope: Reg,
}

impl<'a> Compiler<'a> {
    pub(super) fn differentiate(&mut self, l: Loc, f: Function<'a>, x: Value) -> Res<Value> {
        let seed = Dual {
            value: x
                .single(l)
                .map_err(|_| l.err("diff requires a scalar argument"))?,
            slope: self.b.constant(l, 1.into())?,
        };
        let result = self.dual_call(l, f, &[seed])?;
        Ok(Value {
            shape: Shape::Record(vec![
                (Rc::from("value"), Shape::Array(vec![])),
                (Rc::from("slope"), Shape::Array(vec![])),
            ]),
            regs: vec![result.value, result.slope],
        })
    }

    fn dual_call(&mut self, l: Loc, f: Function<'a>, args: &[Dual]) -> Res<Dual> {
        if self.b.calls.len() >= 48 {
            return Err(l.err("function expansion exceeds 48 calls"));
        }
        // Only the callee's parameters carry tangents across a call. A
        // reference to a captured global always has slope zero.
        let local = f
            .params
            .iter()
            .map(String::as_str)
            .zip(args.iter().copied())
            .collect();
        self.b.calls.push(l.line);
        let caller = std::mem::replace(&mut self.scope, f.declared);
        let result = self.dual_expr(f.body, &local);
        self.scope = caller;
        self.b.calls.pop();
        result.map_err(|e| format!("{e} (called at {}:{})", l.line, l.col))
    }

    fn dual_expr(&mut self, e: &'a Expr, local: &HashMap<&str, Dual>) -> Res<Dual> {
        self.charge(e.loc, 1)?;
        if self.depth >= 192 {
            return Err(e.loc.err("expanded expression is too deep"));
        }
        self.depth += 1;
        let result = self.dual_expand(e, local);
        self.depth -= 1;
        result
    }

    fn dual_expand(&mut self, e: &'a Expr, local: &HashMap<&str, Dual>) -> Res<Dual> {
        let l = e.loc;
        match &e.kind {
            Kind::Num(n) => Ok(Dual {
                value: self.b.constant(l, n.clone())?,
                slope: self.b.constant(l, 0.into())?,
            }),
            Kind::Name(n) => {
                if let Some(&arg) = local.get(n.as_str()) {
                    return Ok(arg);
                }
                let global = self
                    .globals
                    .get(n.as_str())
                    .ok_or_else(|| l.err("unbound value"))?;
                Ok(Dual {
                    value: global
                        .single(l)
                        .map_err(|_| l.err(format!("diff requires scalar global '{n}'")))?,
                    slope: self.b.constant(l, 0.into())?,
                })
            }
            Kind::Unary(op, x) if op == "+" => self.dual_expr(x, local),
            Kind::Unary(op, x) if op == "-" => {
                let a = self.dual_expr(x, local)?;
                let zero = self.b.constant(l, 0.into())?;
                Ok(Dual {
                    value: self.b.value(l, 11, &[zero, a.value])?,
                    slope: self.b.value(l, 11, &[zero, a.slope])?,
                })
            }
            Kind::Binary(op, x, y) if op == "**" => {
                let base = self.dual_expr(x, local)?;
                self.dual_power(l, base, exponent(y)?)
            }
            Kind::Binary(op, x, y) if matches!(op.as_str(), "+" | "-" | "*") => {
                let a = self.dual_expr(x, local)?;
                let b = self.dual_expr(y, local)?;
                if op == "*" {
                    return self.dual_product(l, a, b);
                }
                let code = if op == "+" { 10 } else { 11 };
                Ok(Dual {
                    value: self.b.value(l, code, &[a.value, b.value])?,
                    slope: self.b.value(l, code, &[a.slope, b.slope])?,
                })
            }
            Kind::Call(name, args) => {
                if let Some(&f) = self
                    .functions
                    .get(name.as_str())
                    .filter(|f| f.declared < self.scope)
                {
                    let values = args
                        .iter()
                        .map(|arg| self.dual_expr(arg, local))
                        .collect::<Res<Vec<_>>>()?;
                    self.dual_call(l, f, &values)
                } else if name == "poly" {
                    self.dual_poly(l, &args[0], &args[1], local)
                } else {
                    Err(l.err(format!("diff requires a polynomial, cannot call '{name}'")))
                }
            }
            _ => Err(l.err("diff requires a scalar polynomial using +, -, * and **")),
        }
    }

    fn dual_product(&mut self, l: Loc, a: Dual, b: Dual) -> Res<Dual> {
        self.charge(l, 4)?;
        let value = self.b.value(l, 12, &[a.value, b.value])?;
        let left = self.b.value(l, 12, &[a.slope, b.value])?;
        let right = self.b.value(l, 12, &[a.value, b.slope])?;
        let slope = self.b.value(l, 10, &[left, right])?;
        Ok(Dual { value, slope })
    }

    fn dual_power(&mut self, l: Loc, base: Dual, exponent: u32) -> Res<Dual> {
        if exponent == 0 {
            return Ok(Dual {
                value: self.b.constant(l, 1.into())?,
                slope: self.b.constant(l, 0.into())?,
            });
        }
        let mut result = base;
        for bit in (0..exponent.ilog2()).rev() {
            result = self.dual_product(l, result, result)?;
            if exponent & (1 << bit) != 0 {
                result = self.dual_product(l, result, base)?;
            }
        }
        Ok(result)
    }

    fn dual_poly(
        &mut self,
        l: Loc,
        coeffs: &'a Expr,
        x: &'a Expr,
        local: &HashMap<&str, Dual>,
    ) -> Res<Dual> {
        let invalid = || {
            coeffs
                .loc
                .err("diff requires a list or global vector of poly coefficients")
        };
        let values = match &coeffs.kind {
            Kind::List(items) if items.len() <= MAX_STATIC => items
                .iter()
                .map(|c| self.dual_expr(c, local))
                .collect::<Res<Vec<_>>>()?,
            Kind::Name(n) if !local.contains_key(n.as_str()) => {
                let v = self.globals.get(n.as_str()).ok_or_else(invalid)?;
                if !matches!(&v.shape, Shape::Array(d) if d.len() == 1) {
                    return Err(invalid());
                }
                let slope = self.b.constant(coeffs.loc, 0.into())?;
                v.regs.iter().map(|&value| Dual { value, slope }).collect()
            }
            _ => return Err(invalid()),
        };
        self.charge(coeffs.loc, values.len() * 2)?;
        let x = self.dual_expr(x, local)?;
        let mut iter = values.into_iter();
        let Some(mut acc) = iter.next() else {
            let zero = self.b.constant(l, 0.into())?;
            return Ok(Dual {
                value: zero,
                slope: zero,
            });
        };
        for c in iter {
            let p = self.dual_product(l, acc, x)?;
            acc = Dual {
                value: self.b.value(l, 10, &[p.value, c.value])?,
                slope: self.b.value(l, 10, &[p.slope, c.slope])?,
            };
        }
        Ok(acc)
    }
}
