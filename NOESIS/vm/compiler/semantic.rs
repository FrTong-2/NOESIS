//! Specialize expressions at the call site while preserving evaluation order.
use super::*;

impl<'a> Compiler<'a> {
    pub(super) fn expr(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Res<Value> {
        self.charge(e.loc, 1)?;
        if self.depth >= 192 {
            return Err(e.loc.err("expanded expression is too deep"));
        }
        self.depth += 1;
        let result = self.expand(e, env);
        self.depth -= 1;
        result
    }
    fn expand(&mut self, e: &'a Expr, env: &mut Env<'a>) -> Res<Value> {
        let l = e.loc;
        match &e.kind {
            Kind::Num(n) => Ok(Value::scalar(self.b.constant(l, n.clone())?)),
            Kind::Name(n) => {
                let v = env
                    .iter()
                    .rev()
                    .find(|(k, _)| *k == n)
                    .map(|(_, v)| v)
                    .or_else(|| self.globals.get(n.as_str()))
                    .ok_or_else(|| l.err("unbound value"))?;
                let cost = v.shape.cost(0);
                if cost > MAX_WORK - self.work {
                    return Err(l.err("value expansion too large"));
                }
                self.work += cost;
                Ok(v.clone())
            }
            Kind::Field(base, name) => {
                let v = self.expr(base, env)?;
                let Shape::Record(fields) = v.shape else {
                    return Err(l.err("field access requires a record"));
                };
                let mut offset = 0;
                for (key, shape) in fields {
                    let end = offset + shape.width();
                    if key.as_ref() == name {
                        return Ok(Value {
                            shape,
                            regs: v.regs[offset..end].to_vec(),
                        });
                    }
                    offset = end;
                }
                Err(l.err(format!("no field '{name}'")))
            }
            Kind::Record(items) => {
                let mut fields = Vec::new();
                let mut regs = Vec::new();
                for (n, x) in items {
                    let v = self.expr(x, env)?;
                    v.data(l)?;
                    self.charge(l, v.shape.cost(1) + n.len())?;
                    fields.push((Rc::from(n.as_str()), v.shape));
                    regs.extend(v.regs);
                    if regs.len() > MAX_STATIC {
                        return Err(l.err("record too large"));
                    }
                }
                Ok(Value {
                    shape: Shape::Record(fields),
                    regs,
                })
            }
            Kind::Index(base, indices) => {
                let mut v = self.expr(base, env)?;
                for &idx in indices {
                    let dims = v.dims(l)?;
                    if idx >= dims.first().copied().unwrap_or(0) {
                        return Err(l.err(format!("index {idx} out of bounds for {dims:?}")));
                    }
                    let width = dims.get(1).copied().unwrap_or(1);
                    self.charge(l, width)?;
                    v = Value::array(
                        dims[1..].to_vec(),
                        v.regs[idx * width..(idx + 1) * width].to_vec(),
                    );
                }
                Ok(v)
            }
            Kind::List(items) => {
                let mut shape = vec![items.len()];
                let mut regs = vec![];
                if items.len() > MAX_STATIC {
                    return Err(l.err("array too large"));
                }
                for (i, x) in items.iter().enumerate() {
                    let v = self.expr(x, env)?;
                    let d = v.dims(x.loc)?;
                    if i == 0 {
                        shape.extend(d)
                    }
                    if d.len() >= 2 || d != &shape[1..] {
                        return Err(x.loc.err("expected scalars or equal length rows"));
                    }
                    self.charge(l, v.regs.len())?;
                    regs.extend(v.regs);
                    if regs.len() > MAX_STATIC {
                        return Err(l.err("array too large"));
                    }
                }
                Ok(Value::array(shape, regs))
            }
            Kind::If(cond, yes, no) => {
                let c = self.expr(cond, env)?.single(cond.loc)?;
                let br = self.start_if(l, c)?;
                let left = self.expr(yes, env)?;
                let (dest, skip) = self.start_else(l, br, left)?;
                let right = self.expr(no, env)?;
                self.end_if(l, skip, dest, right)
            }
            Kind::Reduce(name, var, domain, body, filter) => {
                let domain = self.expr(domain, env)?;
                self.reduce(l, name, domain, Some((var, body, filter.as_deref())), env)
            }
            Kind::Call(name, args)
                if name == "matpow"
                    && !self
                        .functions
                        .get(name.as_str())
                        .is_some_and(|f| f.declared < self.scope) =>
            {
                let matrix = self.expr(&args[0], env)?;
                self.power(l, matrix, exponent(&args[1])?, true)
            }
            Kind::Call(name, args)
                if name == "diff"
                    && !self
                        .functions
                        .get(name.as_str())
                        .is_some_and(|f| f.declared < self.scope) =>
            {
                let Kind::Name(f) = &args[0].kind else {
                    return Err(l.err("expected a named polynomial"));
                };
                let x = self.expr(&args[1], env)?;
                self.differentiate(l, self.functions[f.as_str()], x)
            }
            Kind::Call(name, args) if name == "fold" => {
                let Kind::Name(f) = &args[0].kind else {
                    return Err(l.err("expected a state function"));
                };
                let init = self.expr(&args[1], env)?;
                let domain = self.expr(&args[2], env)?;
                self.fold(l, self.functions[f.as_str()], init, domain)
            }
            Kind::Call(name, args) => {
                let mut values = vec![];
                for arg in args {
                    values.push(self.expr(arg, env)?)
                }
                // A later user definition of count/any/all cannot change an earlier body.
                if let Some(&func) = self
                    .functions
                    .get(name.as_str())
                    .filter(|f| f.declared < self.scope)
                {
                    self.call(l, func, values)
                } else {
                    if matches!(name.as_str(), "poly" | "outer" | "trace" | "det" | "sumsq") {
                        self.math(l, name, values)
                    } else {
                        self.builtin(l, name, values, env)
                    }
                }
            }
            Kind::Unary(op, x) => {
                let a = self.expr(x, env)?;
                a.dims(l)?;
                match op.as_str() {
                    "+" => Ok(a),
                    "not" => Ok(Value::scalar(self.b.value(l, 20, &[a.single(l)?])?)),
                    _ => {
                        let zero = Value::scalar(self.b.constant(l, 0.into())?);
                        self.binary(l, "-", zero, a)
                    }
                }
            }
            Kind::Binary(op, a, b) => {
                let x = self.expr(a, env)?;
                if op == "**" {
                    return self.power(l, x, exponent(b)?, false);
                }
                if matches!(op.as_str(), "and" | "or") {
                    let br = self.start_if(l, x.single(a.loc)?)?;
                    let left = if op == "and" {
                        self.bool_expr(l, b, env)?
                    } else {
                        Value::scalar(self.b.constant(l, 1.into())?)
                    };
                    let (dest, skip) = self.start_else(l, br, left)?;
                    let right = if op == "or" {
                        self.bool_expr(l, b, env)?
                    } else {
                        Value::scalar(self.b.constant(l, 0.into())?)
                    };
                    return self.end_if(l, skip, dest, right);
                }
                let y = self.expr(b, env)?;
                match op.as_str() {
                    ".." => Ok(Value {
                        shape: Shape::Interval,
                        regs: vec![x.single(l)?, y.single(l)?],
                    }),
                    "@" => self.matmul(l, x, y),
                    _ => self.binary(l, op, x, y),
                }
            }
        }
    }

    pub(super) fn call(&mut self, l: Loc, f: Function<'a>, args: Vec<Value>) -> Res<Value> {
        if self.b.calls.len() >= 48 {
            return Err(l.err("function expansion exceeds 48 calls"));
        }
        let mut local = f
            .params
            .iter()
            .map(String::as_str)
            .zip(args)
            .collect::<Env>();
        self.b.calls.push(l.line);
        let caller = std::mem::replace(&mut self.scope, f.declared);
        let result = self.expr(f.body, &mut local);
        self.scope = caller;
        self.b.calls.pop();
        result.map_err(|e| format!("{e} (called at {}:{})", l.line, l.col))
    }
    fn bool_expr(&mut self, l: Loc, e: &'a Expr, env: &mut Env<'a>) -> Res<Value> {
        let r = self.expr(e, env)?.single(e.loc)?;
        Ok(Value::scalar(self.truth(l, r)?))
    }
    pub(super) fn truth(&mut self, l: Loc, x: Reg) -> Res<Reg> {
        let neg = self.b.value(l, 20, &[x])?;
        self.b.value(l, 20, &[neg])
    }
    pub(super) fn start_if(&mut self, l: Loc, c: Reg) -> Res<usize> {
        let br = self.b.emit(l, 4, &[c])?;
        self.b.enter();
        Ok(br)
    }
    pub(super) fn start_else(&mut self, l: Loc, br: usize, left: Value) -> Res<(Value, usize)> {
        left.data(l)?;
        let mut regs = vec![];
        for r in left.regs {
            regs.push(self.b.value(l, 6, &[r])?);
        }
        self.b.leave();
        let skip = self.b.emit(l, 3, &[])?;
        self.b.edges(br, &[br + 1, self.b.here()]);
        self.b.enter();
        Ok((
            Value {
                shape: left.shape,
                regs,
            },
            skip,
        ))
    }
    pub(super) fn end_if(&mut self, l: Loc, skip: usize, dest: Value, right: Value) -> Res<Value> {
        if dest.shape != right.shape {
            return Err(l.err("conditional branches require matching shapes and fields"));
        }
        for (&dst, src) in dest.regs.iter().zip(right.regs) {
            self.b.emit(l, 6, &[dst, src])?;
        }
        self.b.leave();
        self.b.edges(skip, &[self.b.here()]);
        Ok(dest)
    }

    pub(super) fn binary(&mut self, l: Loc, key: &str, x: Value, y: Value) -> Res<Value> {
        let (a, b) = (x.dims(l)?, y.dims(l)?);
        if !a.is_empty() && !b.is_empty() && a != b {
            return Err(l.err(format!("shape mismatch {a:?} {key} {b:?}")));
        }
        let d = if a.is_empty() { b } else { a };
        let count = d.iter().product();
        self.charge(l, count)?;
        let op = match key {
            "+" => 10,
            "-" => 11,
            "*" => 12,
            "//" => 13,
            "%" => 14,
            "==" | "!=" => 15,
            "<" | ">" | "<=" | ">=" => 16,
            _ => return Err(l.err("unknown operator")),
        };
        let mut regs = vec![];
        for i in 0..count {
            let mut args = [
                x.regs[if a.is_empty() { 0 } else { i }],
                y.regs[if b.is_empty() { 0 } else { i }],
            ];
            if matches!(key, ">" | "<=") {
                args.swap(0, 1)
            }
            let mut r = self.b.value(l, op, &args)?;
            if matches!(key, "!=" | "<=" | ">=") {
                r = self.b.value(l, 20, &[r])?
            }
            regs.push(r);
        }
        Ok(Value::array(d.to_vec(), regs))
    }
    pub(super) fn matmul(&mut self, l: Loc, x: Value, y: Value) -> Res<Value> {
        let (a, b) = (x.dims(l)?, y.dims(l)?);
        if a.is_empty() || b.is_empty() || a.last() != b.first() {
            return Err(l.err(format!("incompatible shapes {a:?} @ {b:?}")));
        }
        let n = b[0];
        let m = if a.len() == 2 { a[0] } else { 1 };
        let p = b.get(1).copied().unwrap_or(1);
        if m * p > MAX_STATIC {
            return Err(l.err("matrix result too large"));
        }
        self.charge(l, m * p * (1 + n))?;
        let mut regs = vec![];
        for i in 0..m {
            for j in 0..p {
                let mut sum = None;
                for k in 0..n {
                    let r = self
                        .b
                        .value(l, 12, &[x.regs[i * n + k], y.regs[k * p + j]])?;
                    sum = Some(if let Some(s) = sum {
                        self.b.value(l, 10, &[s, r])?
                    } else {
                        r
                    });
                }
                regs.push(if let Some(s) = sum {
                    s
                } else {
                    self.b.constant(l, 0.into())?
                });
            }
        }
        let mut dims = a[..a.len() - 1].to_vec();
        dims.extend(&b[1..]);
        Ok(Value::array(dims, regs))
    }
    fn builtin(&mut self, l: Loc, n: &str, args: Vec<Value>, env: &mut Env<'a>) -> Res<Value> {
        if n == "input" {
            return Ok(Value::scalar(self.b.value(l, 7, &[])?));
        }
        let mut it = args.into_iter();
        let first = it.next().ok_or_else(|| l.err("argument required"))?;
        if matches!(n, "sum" | "product" | "count" | "any" | "all") {
            return self.reduce(l, n, first, None, env);
        }
        let d = first.dims(l)?;
        if n == "len" {
            let len = d.first().ok_or_else(|| l.err("len requires an array"))?;
            return Ok(Value::scalar(self.b.constant(l, BigInt::from(*len))?));
        }
        if n == "transpose" {
            let &[m, n] = d else {
                return Err(l.err("transpose requires a matrix"));
            };
            self.charge(l, m * n)?;
            let mut regs = Vec::with_capacity(m * n);
            for j in 0..n {
                for i in 0..m {
                    regs.push(first.regs[i * n + j])
                }
            }
            return Ok(Value::array(vec![n, m], regs));
        }
        if n == "dot" {
            let second = it.next().unwrap();
            if d.len() != 1 || second.dims(l)?.len() != 1 {
                return Err(l.err("dot requires two vectors"));
            }
            return self.matmul(l, first, second);
        }
        let a = first.single(l)?;
        if n == "abs" {
            let z = self.b.constant(l, 0.into())?;
            let c = self.b.value(l, 16, &[a, z])?;
            let br = self.start_if(l, c)?;
            let neg = Value::scalar(self.b.value(l, 11, &[z, a])?);
            let (dest, skip) = self.start_else(l, br, neg)?;
            return self.end_if(l, skip, dest, first);
        }
        let other = it.next().ok_or_else(|| l.err("expected two arguments"))?;
        let c = self.b.value(l, 16, &[a, other.single(l)?])?;
        let (yes, no) = if n == "min" {
            (first, other)
        } else {
            (other, first)
        };
        let br = self.start_if(l, c)?;
        let (dest, skip) = self.start_else(l, br, yes)?;
        self.end_if(l, skip, dest, no)
    }
}
