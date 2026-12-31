//! NOESIS source compiler. All guest arithmetic is lowered to NVM instructions.
mod diff;
mod formula;
mod lower;
mod math;
mod reduction;
mod semantic;
mod syntax;
use crate::Program;
use lower::Builder;
use num_bigint::BigInt;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use syntax::{Expr, Kind, Stmt, StmtKind};

type Res<T> = Result<T, String>;
type Reg = usize;
const MAX_STATIC: usize = 65_536;
const MAX_WORK: usize = 1_000_000;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Loc {
    pub line: usize,
    pub col: usize,
}
impl Loc {
    pub fn err(self, msg: impl fmt::Display) -> String {
        format!("{}:{}: {msg}", self.line, self.col)
    }
}
#[derive(Clone, Debug)]
pub struct Origin {
    pub loc: Loc,
    pub calls: Vec<usize>,
}
#[derive(Debug)]
pub struct Compilation {
    pub program: Program,
    pub origins: Vec<Origin>,
    pub outputs: Vec<String>,
    pub peak_registers: usize,
    pub shared: usize,
    pub simplified: usize,
    pub hoisted: usize,
    pub closed_sums: usize,
}

#[derive(Clone, Eq, PartialEq, Debug)]
enum Shape {
    Array(Vec<usize>),
    Interval,
    Record(Vec<(Rc<str>, Shape)>),
}
impl Shape {
    fn width(&self) -> usize {
        match self {
            Self::Array(d) => d.iter().product(),
            Self::Interval => 2,
            Self::Record(fields) => fields.iter().map(|(_, t)| t.width()).sum(),
        }
    }
    // Include empty fields in the work budget. Empty arrays need no registers.
    fn cost(&self, depth: usize) -> usize {
        if depth > 32 {
            return MAX_WORK + 1;
        }
        match self {
            Self::Record(fields) => {
                1 + fields
                    .iter()
                    .map(|(name, t)| name.len() + t.cost(depth + 1))
                    .sum::<usize>()
            }
            _ => self.width().max(1),
        }
    }
    fn label(&self) -> String {
        match self {
            Self::Array(d) if d.is_empty() => "int".into(),
            Self::Array(d) => format!("{d:?}"),
            Self::Interval => "interval".into(),
            Self::Record(fields) => format!(
                "{{{}}}",
                fields
                    .iter()
                    .map(|(f, t)| format!("{f}: {}", t.label()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}
#[derive(Clone)]
struct Value {
    shape: Shape,
    regs: Vec<Reg>,
}
impl Value {
    fn scalar(r: Reg) -> Self {
        Self::array(vec![], vec![r])
    }
    fn array(d: Vec<usize>, regs: Vec<Reg>) -> Self {
        Self {
            shape: Shape::Array(d),
            regs,
        }
    }
    fn dims(&self, loc: Loc) -> Res<&[usize]> {
        match &self.shape {
            Shape::Array(d) => Ok(d),
            _ => Err(loc.err("expected an integer, vector or matrix")),
        }
    }
    fn single(&self, loc: Loc) -> Res<Reg> {
        if self.dims(loc)?.is_empty() {
            Ok(self.regs[0])
        } else {
            Err(loc.err("expected a scalar"))
        }
    }
    fn data(&self, loc: Loc) -> Res<()> {
        if self.shape == Shape::Interval {
            Err(loc.err("reduce the interval before using its value"))
        } else {
            Ok(())
        }
    }
}
type Env<'a> = Vec<(&'a str, Value)>;
#[derive(Clone, Copy)]
struct Function<'a> {
    declared: usize,
    params: &'a [String],
    body: &'a Expr,
}
struct Compiler<'a> {
    b: Builder,
    globals: HashMap<&'a str, Value>,
    functions: HashMap<&'a str, Function<'a>>,
    work: usize,
    depth: usize,
    scope: usize,
    motion: bool,
    hoisted: usize,
    formulas: bool,
    closed_sums: usize,
}

fn exponent(e: &Expr) -> Res<u32> {
    if let Kind::Num(n) = &e.kind {
        if let Ok(k @ 0..=4096) = u32::try_from(n) {
            return Ok(k);
        }
    }
    Err(e
        .loc
        .err("expected a nonnegative literal exponent in 0..4096"))
}

fn arity(name: &str) -> Option<usize> {
    match name {
        "input" => Some(0),
        "sum" | "product" | "count" | "any" | "all" | "len" | "transpose" | "abs" => Some(1),
        "trace" | "det" | "sumsq" => Some(1),
        "min" | "max" | "dot" | "diff" | "poly" | "matpow" | "outer" => Some(2),
        "fold" => Some(3),
        _ => None,
    }
}
impl<'a> Compiler<'a> {
    fn charge(&mut self, site: Loc, cost: usize) -> Res<()> {
        self.work = self.work.saturating_add(cost);
        if self.work > MAX_WORK {
            return Err(site
                .err("static expansion too large, split the computation or use a runtime range"));
        }
        Ok(())
    }
    fn validate(&self, e: &'a Expr, local: &mut HashSet<&'a str>) -> Res<()> {
        let l = e.loc;
        match &e.kind {
            Kind::Name(n) => {
                if !local.contains(n.as_str()) && !self.globals.contains_key(n.as_str()) {
                    return Err(l.err(format!("undefined name '{n}'")));
                }
            }
            Kind::Call(n, args) => {
                let need = self
                    .functions
                    .get(n.as_str())
                    .map(|f| f.params.len())
                    .or_else(|| arity(n))
                    .ok_or_else(|| {
                        l.err(format!(
                            "undefined function '{n}' (declare before use, no recursion)"
                        ))
                    })?;
                if need != args.len() {
                    return Err(l.err(format!("{n} takes {need} arguments, got {}", args.len())));
                }
                if n == "matpow" && !self.functions.contains_key(n.as_str()) {
                    exponent(&args[1])?;
                }
                let start = if n == "diff" && !self.functions.contains_key(n.as_str()) {
                    if !matches!(&args[0].kind, Kind::Name(f) if self.functions.get(f.as_str()).is_some_and(|f|f.params.len()==1))
                    {
                        return Err(l.err("diff requires a named one-argument function"));
                    }
                    1
                } else if n == "fold" {
                    if !matches!(&args[0].kind, Kind::Name(f) if self.functions.get(f.as_str()).is_some_and(|f|f.params.len()==2))
                    {
                        return Err(l.err("fold requires a named two-argument function"));
                    }
                    1
                } else {
                    0
                };
                for a in &args[start..] {
                    self.validate(a, local)?;
                }
            }
            Kind::Reduce(_, n, domain, body, filter) => {
                self.validate(domain, local)?;
                let added = local.insert(n);
                if let Some(f) = filter {
                    self.validate(f, local)?;
                }
                self.validate(body, local)?;
                if added {
                    local.remove(n.as_str());
                }
            }
            Kind::List(items) => {
                for item in items {
                    self.validate(item, local)?;
                }
            }
            Kind::Record(fields) => {
                for (_, val) in fields {
                    self.validate(val, local)?;
                }
            }
            Kind::Field(x, _) | Kind::Index(x, _) | Kind::Unary(_, x) => self.validate(x, local)?,
            Kind::Binary(op, a, b) => {
                if op == "**" {
                    exponent(b)?;
                }
                self.validate(a, local)?;
                self.validate(b, local)?;
            }
            Kind::If(c, a, b) => {
                self.validate(c, local)?;
                self.validate(a, local)?;
                self.validate(b, local)?;
            }
            Kind::Num(_) => (),
        }
        Ok(())
    }
    fn build(stmts: &'a [Stmt], optimize: bool, motion: bool, formulas: bool) -> Res<Compilation> {
        let mut s = Compiler {
            b: Builder::new(optimize),
            globals: HashMap::new(),
            functions: HashMap::new(),
            work: 0,
            depth: 0,
            scope: 0,
            motion,
            hoisted: 0,
            formulas,
            closed_sums: 0,
        };
        let mut outputs = vec![];
        for stmt in stmts {
            s.scope = stmt.loc.line;
            if let StmtKind::Let(name) | StmtKind::Def(name, _) = &stmt.kind {
                let n = name.as_str();
                // Later additions may be shadowed to preserve earlier programs.
                let reserved = matches!(
                    n,
                    "sum"
                        | "product"
                        | "fold"
                        | "abs"
                        | "transpose"
                        | "len"
                        | "dot"
                        | "min"
                        | "max"
                        | "input"
                );
                if s.globals.contains_key(n) || s.functions.contains_key(n) || reserved {
                    return Err(stmt.loc.err(format!("name '{n}' already defined")));
                }
            }
            let mut local = HashSet::new();
            if let StmtKind::Def(_, params) = &stmt.kind {
                for param in params {
                    if !local.insert(param.as_str()) {
                        return Err(stmt.loc.err("duplicate parameter"));
                    }
                }
            }
            s.validate(&stmt.expr, &mut local)?;
            match &stmt.kind {
                StmtKind::Def(n, params) => {
                    s.functions.insert(
                        n,
                        Function {
                            declared: stmt.loc.line,
                            params,
                            body: &stmt.expr,
                        },
                    );
                }
                StmtKind::Let(n) => {
                    let v = s.expr(&stmt.expr, &mut vec![])?;
                    s.globals.insert(n, v);
                }
                StmtKind::Out => {
                    let v = s.expr(&stmt.expr, &mut vec![])?;
                    v.data(stmt.loc)?;
                    outputs.push(v.shape.label());
                    for r in v.regs {
                        s.b.emit(stmt.loc, 8, &[r])?;
                    }
                }
            }
        }
        if outputs.is_empty() {
            return Err("expected at least one 'out' statement".into());
        }
        let (shared, simplified) = (s.b.shared, s.b.simplified);
        let (program, origins, peak_registers) = s.b.finish(stmts.last().unwrap().loc)?;
        // Canonical NSB size limits apply to in-memory compilation as well.
        program.encode()?;
        Ok(Compilation {
            program,
            origins,
            outputs,
            peak_registers,
            shared,
            simplified,
            hoisted: s.hoisted,
            closed_sums: s.closed_sums,
        })
    }
}

/// Compile UTF-8 with deterministic lowering and source locations. No host evaluation.
pub fn compile(source: &[u8]) -> Res<Compilation> {
    compile_with(source, true)
}
pub fn compile_with(source: &[u8], optimize: bool) -> Res<Compilation> {
    compile_mode(source, optimize, optimize, optimize)
}

pub(crate) fn compile_mode(
    source: &[u8],
    optimize: bool,
    motion: bool,
    formulas: bool,
) -> Res<Compilation> {
    if source.len() > crate::formats::MAX_SOURCE {
        return Err("source exceeds 1 MiB".into());
    }
    let text = std::str::from_utf8(source).map_err(|_| "source must be valid UTF-8")?;
    // Bound syntactic depth and expansion independently of the calling thread's stack.
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(32 << 20)
            .spawn_scoped(scope, move || {
                let stmts = syntax::parse(text)?;
                // Check the original expansion first. A shortcut must not
                // bypass source limits or turn ill-typed code into a value.
                let mut result = Compiler::build(&stmts, optimize, motion, false);
                if motion
                    && result
                        .as_ref()
                        .is_err_and(|e| e.contains("register pressure"))
                {
                    result = Compiler::build(&stmts, optimize, false, false);
                }
                match result {
                    Err(e) if optimize && e.contains("register pressure") => {
                        Compiler::build(&stmts, false, false, false)
                    }
                    Ok(mut original) => {
                        // The first pass counts candidates. Extra registers
                        // or nodes might push the rewritten graph over budget.
                        if formulas && original.closed_sums > 0 {
                            if let Ok(faster) = Compiler::build(&stmts, true, motion, true) {
                                return Ok(faster);
                            }
                        }
                        original.closed_sums = 0;
                        Ok(original)
                    }
                    result => result,
                }
            })
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "compiler worker failed".to_string())?
    })
}
