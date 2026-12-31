//! Standalone lexer and precedence parser. Tokens borrow the UTF-8 input.
//! Locations count Unicode scalar values, independently of the file's newline encoding.
use super::Loc;
use num_bigint::BigInt;
use num_traits::ToPrimitive;
use std::collections::HashSet;

const MAX_DEPTH: usize = 96;
const MAX_TOKENS: usize = 262_144;
const MAX_BITS: u64 = 4096;

#[derive(Debug)]
pub struct Stmt {
    pub loc: Loc,
    pub kind: StmtKind,
    pub expr: Expr,
}

#[derive(Debug)]
pub enum StmtKind {
    Out,
    Let(String),
    Def(String, Vec<String>),
}

#[derive(Debug)]
pub struct Expr {
    pub loc: Loc,
    pub kind: Kind,
}

#[derive(Debug)]
pub enum Kind {
    Num(BigInt),
    Name(String),
    List(Vec<Expr>),
    Record(Vec<(String, Expr)>),
    Field(Box<Expr>, String),
    Index(Box<Expr>, Vec<usize>),
    Call(String, Vec<Expr>),
    // Operator, binder, iteration domain, body, optional predicate.
    Reduce(String, String, Box<Expr>, Box<Expr>, Option<Box<Expr>>),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    // Condition, true branch, false branch.
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

type Parsed<T> = Result<T, String>;

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    loc: Loc,
}

impl Token<'_> {
    fn is_name(self) -> bool {
        self.text.chars().next().is_some_and(start)
            && !matches!(
                self.text,
                "out" | "if" | "else" | "for" | "in" | "not" | "and" | "or"
            )
    }
}

fn start(c: char) -> bool {
    c == '_' || unicode_ident::is_xid_start(c)
}

fn lex(text: &str) -> Parsed<Vec<Token<'_>>> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut opens: Vec<(char, Loc)> = Vec::new();
    let mut chars = text.char_indices().peekable();
    let mut pos = Loc { line: 1, col: 1 };
    let mut count = 0;
    while let Some((begin, ch)) = chars.next() {
        let loc = pos;
        pos.col += 1;
        match ch {
            ' ' | '\t' => continue,
            '#' => {
                while chars.next_if(|&(_, c)| !matches!(c, '\n' | '\r')).is_some() {
                    pos.col += 1;
                }
                continue;
            }
            '\r' | '\n' => {
                if ch == '\r' {
                    chars.next_if(|&(_, c)| c == '\n');
                }
                if opens.is_empty() && tokens.last().is_some_and(|t| t.text != "\n") {
                    tokens.push(Token { text: "\n", loc });
                }
                pos.line += 1;
                pos.col = 1;
                continue;
            }
            '(' | '[' | '{' => {
                if opens.len() == MAX_DEPTH {
                    return Err(loc.err("more than 96 nested delimiters"));
                }
                opens.push((
                    match ch {
                        '(' => ')',
                        '[' => ']',
                        _ => '}',
                    },
                    loc,
                ));
            }
            ')' | ']' | '}' => {
                if opens.pop().map(|p| p.0) != Some(ch) {
                    return Err(loc.err(format!("unmatched '{ch}'")));
                }
            }
            '0'..='9' => {
                while chars.next_if(|&(_, c)| c.is_ascii_digit()).is_some() {
                    pos.col += 1;
                }
            }
            c if start(c) => {
                while chars
                    .next_if(|&(_, c)| unicode_ident::is_xid_continue(c))
                    .is_some()
                {
                    pos.col += 1;
                }
            }
            _ => {
                if chars
                    .next_if(|&(_, next)| {
                        matches!(
                            (ch, next),
                            ('.', '.')
                                | ('/', '/')
                                | ('*', '*')
                                | ('=' | '!' | '<' | '>', '=')
                                | ('|', '>')
                        )
                    })
                    .is_some()
                {
                    pos.col += 1;
                } else if ch == '/' {
                    return Err(loc.err("integer division is written //"));
                } else if !matches!(
                    ch,
                    ',' | ':' | '.' | '=' | '+' | '-' | '*' | '@' | '%' | '<' | '>'
                ) {
                    return Err(loc.err(format!("unexpected character {ch:?}")));
                }
            }
        }
        count += 1;
        if count > MAX_TOKENS {
            return Err(loc.err("source exceeds 262144 tokens"));
        }
        let end = chars.peek().map_or(text.len(), |&(i, _)| i);
        tokens.push(Token {
            text: &text[begin..end],
            loc,
        });
    }
    if let Some((closer, loc)) = opens.pop() {
        return Err(loc.err(format!("missing '{closer}'")));
    }
    tokens.push(Token { text: "", loc: pos });
    Ok(tokens)
}

fn power(op: &str) -> Option<u8> {
    Some(match op {
        "|>" => 0,
        "if" => 1,
        "or" => 2,
        "and" => 3,
        // Prefix "not" binds at 4. "not x == y" negates the comparison.
        "==" | "!=" | "<" | "<=" | ">" | ">=" => 5,
        ".." => 6,
        "+" | "-" => 7,
        "*" | "@" | "//" | "%" => 8,
        "**" => 9,
        _ => return None,
    })
}

// Bound the height as the tree is built, including long left-associative
// chains. This also bounds recursive destruction on any later parse error.
struct Tree {
    expr: Expr,
    height: usize,
}

impl Tree {
    fn new(loc: Loc, kind: Kind, child_height: usize) -> Parsed<Self> {
        if child_height >= MAX_DEPTH {
            return Err(loc.err("expression exceeds 96 levels, split it into named values"));
        }
        Ok(Tree {
            expr: Expr { loc, kind },
            height: child_height + 1,
        })
    }
}

struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    at: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn current(&self) -> Token<'a> {
        self.tokens[self.at]
    }

    fn take(&mut self, text: &str) -> bool {
        if self.current().text == text {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, text: &str) -> Parsed<()> {
        if self.take(text) {
            Ok(())
        } else {
            Err(self.current().loc.err(format!("expected '{text}'")))
        }
    }

    fn name(&mut self) -> Parsed<Token<'a>> {
        let token = self.current();
        if !token.is_name() {
            return Err(token
                .loc
                .err("expected a name, reserved words are not allowed"));
        }
        self.at += 1;
        Ok(token)
    }

    fn statement(&mut self) -> Parsed<Stmt> {
        let loc = self.current().loc;
        let kind = if self.take("out") {
            StmtKind::Out
        } else {
            let name = self.name()?.text.to_owned();
            let binding = if self.take("(") {
                let mut params = Vec::new();
                let mut seen = HashSet::new();
                if !self.take(")") {
                    loop {
                        let p = self.name()?;
                        if !seen.insert(p.text) {
                            return Err(p.loc.err(format!("duplicate parameter '{}'", p.text)));
                        }
                        params.push(p.text.to_owned());
                        if !self.take(",") {
                            break;
                        }
                    }
                    self.expect(")")?;
                }
                StmtKind::Def(name, params)
            } else {
                StmtKind::Let(name)
            };
            self.expect("=")?;
            binding
        };
        let expr = self.expression(0)?.expr;
        if !matches!(self.current().text, "\n" | "") {
            return Err(self.current().loc.err("expected an operator or a new line"));
        }
        Ok(Stmt { loc, kind, expr })
    }

    fn integer(&mut self) -> Parsed<BigInt> {
        let token = self.current();
        if !token
            .text
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_digit)
        {
            return Err(token.loc.err("index must be a nonnegative decimal literal"));
        }
        self.at += 1;
        let digits = token.text.trim_start_matches('0');
        if digits.is_empty() {
            return Ok(BigInt::ZERO);
        }
        // Reject oversized input before the expensive decimal conversion.
        if digits.len() <= 1234 {
            if let Some(v) = BigInt::parse_bytes(digits.as_bytes(), 10) {
                if v.bits() <= MAX_BITS {
                    return Ok(v);
                }
            }
        }
        Err(token.loc.err("integer literal exceeds 4096 bits"))
    }

    fn index(&mut self) -> Parsed<usize> {
        let loc = self.current().loc;
        self.integer()?
            .to_usize()
            .ok_or_else(|| loc.err("index is too large"))
    }

    fn record(&mut self, loc: Loc) -> Parsed<Tree> {
        let mut fields = Vec::new();
        let mut height = 0;
        let mut seen = HashSet::new();
        if !self.take("}") {
            loop {
                let key = self.name()?;
                if !seen.insert(key.text) {
                    return Err(key.loc.err(format!("duplicate field '{}'", key.text)));
                }
                self.expect(":")?;
                let value = self.expression(0)?;
                height = height.max(value.height);
                fields.push((key.text.to_owned(), value.expr));
                if !self.take(",") {
                    break;
                }
            }
            self.expect("}")?;
        }
        Tree::new(loc, Kind::Record(fields), height)
    }

    fn sequence(&mut self, head: Token<'a>, first: Option<Tree>) -> Parsed<Tree> {
        let list = head.text == "[";
        let closing = if list { "]" } else { ")" };
        let mut args = Vec::new();
        let mut height = 0;
        if let Some(arg) = first {
            height = arg.height;
            args.push(arg.expr);
        }
        if !self.take(closing) {
            loop {
                let arg = self.expression(0)?;
                if !list && args.is_empty() && self.take("for") {
                    return self.reduction(head, arg);
                }
                height = height.max(arg.height);
                args.push(arg.expr);
                if !self.take(",") {
                    break;
                }
            }
            self.expect(closing)?;
        }
        let kind = if list {
            Kind::List(args)
        } else {
            Kind::Call(head.text.into(), args)
        };
        Tree::new(head.loc, kind, height)
    }

    fn reduction(&mut self, head: Token<'a>, body: Tree) -> Parsed<Tree> {
        if !matches!(head.text, "sum" | "product" | "count" | "all" | "any") {
            return Err(head
                .loc
                .err("only sum, product, count, all and any accept a comprehension"));
        }
        let binder = self.name()?.text;
        self.expect("in")?;
        // At this level "if" begins a filter. Use parentheses around a
        // conditional expression or pipeline that supplies the domain.
        let domain = self.expression(2)?;
        let mut height = body.height.max(domain.height);
        let filter = if self.take("if") {
            let pred = self.expression(0)?;
            height = height.max(pred.height);
            Some(Box::new(pred.expr))
        } else {
            None
        };
        self.expect(")")?;
        Tree::new(
            head.loc,
            Kind::Reduce(
                head.text.into(),
                binder.into(),
                Box::new(domain.expr),
                Box::new(body.expr),
                filter,
            ),
            height,
        )
    }

    fn atom(&mut self) -> Parsed<Tree> {
        let head = self.current();
        if self.take("(") {
            let result = self.expression(0)?;
            self.expect(")")?;
            return Ok(result);
        }
        if self.take("[") {
            return self.sequence(head, None);
        }
        if self.take("{") {
            return self.record(head.loc);
        }
        if head.text.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            return Tree::new(head.loc, Kind::Num(self.integer()?), 0);
        }
        if head.is_name() {
            self.at += 1;
            if self.take("(") {
                return self.sequence(head, None);
            }
            return Tree::new(head.loc, Kind::Name(head.text.into()), 0);
        }
        Err(head.loc.err("expected an expression"))
    }

    fn prefix(&mut self, minimum: u8) -> Parsed<Tree> {
        let token = self.current();
        let op = token.text;
        if matches!(op, "+" | "-") || (op == "not" && minimum <= 4) {
            self.at += 1;
            let v = self.expression(if op == "not" { 4 } else { 9 })?;
            return Tree::new(
                token.loc,
                Kind::Unary(op.into(), Box::new(v.expr)),
                v.height,
            );
        }
        let mut base = self.atom()?;
        loop {
            let loc = self.current().loc;
            let kind = if self.take("[") {
                let mut indices = vec![self.index()?];
                if self.take(",") {
                    indices.push(self.index()?);
                }
                if !self.take("]") {
                    return Err(self
                        .current()
                        .loc
                        .err("expected one or two nonnegative literal indices"));
                }
                Kind::Index(Box::new(base.expr), indices)
            } else if self.take(".") {
                let field = self.name()?.text;
                Kind::Field(Box::new(base.expr), field.into())
            } else {
                return Ok(base);
            };
            base = Tree::new(loc, kind, base.height)?;
        }
    }

    fn pipe(&mut self, left: Tree) -> Parsed<Tree> {
        // A pipeline is a chain of ordinary calls with a single evaluation
        // of each left operand, including expressions with input effects.
        let head = self.name()?;
        let result = if self.take("(") {
            self.sequence(head, Some(left))?
        } else {
            Tree::new(
                head.loc,
                Kind::Call(head.text.into(), vec![left.expr]),
                left.height,
            )?
        };
        let next = self.current();
        if power(next.text).is_some_and(|p| p > 0) || matches!(next.text, "[" | "." | "(") {
            return Err(next.loc.err("a pipeline stage must be a function name or call, group the pipeline in parentheses to use its result"));
        }
        Ok(result)
    }

    fn expression(&mut self, minimum: u8) -> Parsed<Tree> {
        if self.depth >= MAX_DEPTH {
            return Err(self
                .current()
                .loc
                .err("expression nesting exceeds 96 levels"));
        }
        self.depth += 1;
        let mut left = self.prefix(minimum)?;
        while let Some(p) = power(self.current().text) {
            if p < minimum {
                break;
            }
            let op = self.current();
            self.at += 1;
            left = match op.text {
                "|>" => self.pipe(left)?,
                "if" => {
                    let condition = self.expression(p + 1)?;
                    self.expect("else")?;
                    let other = self.expression(p)?;
                    let height = left.height.max(condition.height).max(other.height);
                    Tree::new(
                        op.loc,
                        Kind::If(
                            Box::new(condition.expr),
                            Box::new(left.expr),
                            Box::new(other.expr),
                        ),
                        height,
                    )?
                }
                _ => {
                    let right = self.expression(if op.text == "**" { p } else { p + 1 })?;
                    if matches!(p, 5 | 6) && power(self.current().text) == Some(p) {
                        let msg = if p == 5 {
                            "use 'and' between comparisons"
                        } else {
                            "cannot chain ranges"
                        };
                        return Err(self.current().loc.err(msg));
                    }
                    Tree::new(
                        op.loc,
                        Kind::Binary(op.text.into(), Box::new(left.expr), Box::new(right.expr)),
                        left.height.max(right.height),
                    )?
                }
            };
        }
        self.depth -= 1;
        Ok(left)
    }
}

pub fn parse(text: &str) -> Parsed<Vec<Stmt>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut parser = Parser {
        tokens: lex(text)?,
        at: 0,
        depth: 0,
    };
    let mut result = Vec::new();
    while !parser.current().text.is_empty() {
        result.push(parser.statement()?);
        parser.take("\n");
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(expr: &Expr) -> String {
        let join = |args: &[Expr]| args.iter().map(shape).collect::<Vec<_>>().join(",");
        match &expr.kind {
            Kind::Num(n) => n.to_string(),
            Kind::Name(name) => name.clone(),
            Kind::List(args) => format!("[{}]", join(args)),
            Kind::Record(fields) => fields
                .iter()
                .map(|(name, v)| format!("{name}:{}", shape(v)))
                .collect::<Vec<_>>()
                .join(","),
            Kind::Field(v, f) => format!("{}.{}", shape(v), f),
            Kind::Index(v, i) => format!("{}{:?}", shape(v), i),
            Kind::Call(name, args) => format!("{name}({})", join(args)),
            Kind::Reduce(name, binder, domain, body, filter) => format!(
                "{name}({binder},{},{},{})",
                shape(domain),
                shape(body),
                filter.as_deref().map_or(String::new(), shape)
            ),
            Kind::Unary(op, a) => format!("{op}({})", shape(a)),
            Kind::Binary(op, a, b) => format!("{op}({},{})", shape(a), shape(b)),
            Kind::If(c, y, n) => format!("if({},{},{})", shape(c), shape(y), shape(n)),
        }
    }

    fn expression(source: &str) -> String {
        shape(&parse(&format!("out {source}")).unwrap()[0].expr)
    }

    #[test]
    fn unicode_bom_comments_and_logical_lines() {
        let statements = parse(
            "\u{feff}# comment\r\n  数量 = input()\r\n  out  数量 + 3 # inline\rout π2 + e\u{301}",
        )
        .unwrap();
        assert_eq!(statements.len(), 3);
        assert_eq!(statements[0].loc, Loc { line: 2, col: 3 });
        assert_eq!(statements[0].expr.loc, Loc { line: 2, col: 8 });
        assert_eq!(statements[1].expr.loc, Loc { line: 3, col: 11 });
        assert_eq!(shape(&statements[2].expr), "+(π2,e\u{301})");
        assert!(parse("\r\n\t  # only a comment\n").unwrap().is_empty());
        let rows = parse(
            "总价(价格,\n 数量) = 价格 @ 数量\nf() = 3\nout 总价(\n [1, 2], # test\n [3,\n 4])",
        )
        .unwrap();
        assert!(
            matches!(rows[0].kind, StmtKind::Def(ref name,ref args) if name=="总价" && args==&["价格","数量"])
        );
        assert_eq!(shape(&rows[2].expr), "总价([1,2],[3,4])");
    }

    #[test]
    fn precedence_and_associativity() {
        for (input, expected) in [
            ("a-b-c", "-(-(a,b),c)"),
            ("x @ -y // +2 % 3", "%(//(@(x,-(y)),+(2)),3)"),
            ("1+2..n-1", "..(+(1,2),-(n,1))"),
            ("not x == 0 and y or z", "or(and(not(==(x,0)),y),z)"),
            (
                "(1+2)*3 if a or b else c if d else e",
                "if(or(a,b),*(+(1,2),3),if(d,c,e))",
            ),
            ("-A[1] @ B[0]", "@(-(A[1]),B[0])"),
            ("(A @ B)[1,0]", "@(A,B)[1, 0]"),
            ("M[0, # col\n 12]", "M[0, 12]"),
        ] {
            assert_eq!(expression(input), expected);
        }
    }

    #[test]
    fn pipeline_is_an_ordinary_call_chain() {
        assert_eq!(
            expression("input() |> f |> g(y, 2)"),
            expression("g(f(input()), y, 2)")
        );
        assert_eq!(
            expression("a + b if flag else c |> f() |> g"),
            "g(f(if(flag,+(a,b),c)))"
        );
        assert_eq!(expression("(1..10 |> sum) * 4"), "*(sum(..(1,10)),4)");
        assert_eq!(expression("x |> f(y |> g)"), "f(x,g(y))");
    }

    #[test]
    fn records_preserve_order_and_support_postfix_chains() {
        assert_eq!(
            expression("{balance: 0,\n fees: x # comment\n}"),
            "balance:0,fees:x"
        );
        assert_eq!(
            expression("next(s).items[0].value[2, 1]"),
            "next(s).items[0].value[2, 1]"
        );
        assert_eq!(expression("s.low..s.high"), "..(s.low,s.high)");
    }

    #[test]
    fn comprehensions_separate_body_and_filter() {
        assert_eq!(
            expression("sum(i*i for i in 1..n)"),
            "sum(i,..(1,n),*(i,i),)"
        );
        assert_eq!(
            expression("product(x if x else 1 for x in xs if x!=2)"),
            "product(x,xs,if(x,x,1),!=(x,2))"
        );
        assert_eq!(
            expression("sum(product(i for i in row) for row in a)"),
            "sum(row,a,product(i,row,i,),)"
        );
        for name in ["all", "any", "count"] {
            assert_eq!(expression(&format!("{name}(a)")), format!("{name}(a)"));
            assert_eq!(
                expression(&format!("{name}(i>0 for i in a if i%2==0)")),
                format!("{name}(i,a,>(i,0),==(%(i,2),0))")
            );
        }
    }

    #[test]
    fn reject_malformed_input() {
        for bad in [
            "x = 2 out x",
            "out = 3",
            "f(a,a)=a",
            "x = 1; out x",
            "out 2/3",
            "out a < b == c",
            "out a..b..c",
            "out 3 + not x",
            "out input(,)",
            "out [1,,2]",
            "out [2,]",
            "out [1,2)",
            "out ()",
            "out 0x10",
            "out 1.5",
            "out 2 if x",
            "out x[i]",
            "out a[0,-1]",
            "out a[0,]",
            "out x[1,2,3]",
            "out a\u{202e} + 2",
            "out (1,2)",
            "out a\0",
            "out {x:0, x:1}",
            "out {if: 0}",
            "out a.1",
            "out {x 2}",
            "out s.",
            "out x |> (f)",
            "out x |> f + 1",
            "out x |> 1",
            "out x |> f(x for x in a)",
            "out all(i for i in xs if)",
            "out xyz(i for i in xs)",
        ] {
            assert!(parse(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn depth_digits_and_token_limits() {
        let largest = (BigInt::from(1) << 4096usize) - BigInt::from(1);
        assert_eq!(expression(&largest.to_string()), largest.to_string());
        assert!(parse(&format!("out {}", largest + BigInt::from(1))).is_err());
        assert_eq!(expression(&format!("{}1", "0".repeat(5000))), "1");
        for suffix in ["[0]", ".value", " |> f", " + 1"] {
            assert!(parse(&format!("out a{}", suffix.repeat(MAX_DEPTH - 1))).is_ok());
            assert!(parse(&format!("out a{}", suffix.repeat(MAX_DEPTH))).is_err());
        }
        assert!(parse(&format!("out {}x", "-".repeat(MAX_DEPTH))).is_err());
        assert!(parse(&format!(
            "out {}x{}",
            "f(".repeat(MAX_DEPTH - 1),
            ")".repeat(MAX_DEPTH - 1)
        ))
        .is_ok());
        assert!(parse(&format!(
            "out {}x{}",
            "[".repeat(MAX_DEPTH + 1),
            "]".repeat(MAX_DEPTH + 1)
        ))
        .is_err());
        assert!(lex(&"+".repeat(MAX_TOKENS + 1)).is_err());
    }
}
