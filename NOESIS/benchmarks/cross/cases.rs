use std::io::{self, BufRead, Write};

#[inline(never)]
fn polynomial(n: u64) -> u64 {
    (1..=n).map(|i| i * i * i + 3 * i * i + 2 * i).sum()
}

fn formula(n: u64) -> u64 {
    n * (n + 1) * (n + 2) * (n + 3) / 4
}

fn fib(n: u64) -> u64 {
    let (mut a, mut b) = (0, 1);
    for _ in 0..n {
        (a, b) = (b, a + b);
    }
    a
}

fn main() -> io::Result<()> {
    let compute: fn(u64) -> u64 = match std::env::args().nth(1).as_deref() {
        Some("polynomial") => polynomial,
        Some("formula") => formula,
        Some("fib") => fib,
        _ => panic!("expected polynomial, formula or fib"),
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        writeln!(out, "{}", compute(line?.parse().unwrap()))?;
    }
    out.flush()
}
