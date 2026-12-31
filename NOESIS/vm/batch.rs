//! Run a stream of independent inputs with one decoded program and reusable storage.
use noesis_nvm::{toolchain::Unit, FastProgram, Limits, Machine, Rights};
use std::io::{self, BufRead, Read, Write};

const MAX_DIGITS: usize = 1234;

fn digits(token: &str) -> &str {
    token.strip_prefix(['+', '-']).unwrap_or(token)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("nsbatch: {error}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let usage =
        "nsbatch FILE.ns|FILE.nsp|FILE.nsb [--stats] [--slow]  (stdin: one input tuple per line)";
    let path = args.next().ok_or(usage)?;
    if path == "--help" {
        println!("{usage}");
        return Ok(());
    }
    let (mut stats, mut slow) = (false, false);
    for arg in args {
        if arg == "--stats" {
            stats = true;
        } else if arg == "--slow" {
            slow = true;
        } else {
            return Err(usage.into());
        }
    }
    let program = Unit::load(std::path::Path::new(&path))?.program;
    let steps = Limits::default().steps;
    let mut fast = if slow {
        None
    } else {
        FastProgram::compile(&program)
    };
    let mut wide = if slow {
        None
    } else {
        noesis_nvm::wide::WideProgram::compile(&program)
    };
    let mut promoted = 0u64;
    let mut full = Machine::new(program, Vec::new(), Limits::default(), Rights::default())?;
    let mut output = io::BufWriter::new(io::stdout().lock());
    let mut input = io::stdin().lock();
    let (mut line, mut numbers) = (String::new(), Vec::<i64>::new());
    let (mut count, mut quick) = (0u64, 0u64);
    const MAX_ROW: u64 = 1024 * 1024;
    loop {
        line.clear();
        let len = (&mut input).take(MAX_ROW + 1).read_line(&mut line)?;
        if len == 0 {
            break;
        }
        count += 1;
        if len as u64 > MAX_ROW {
            return Err(format!("row {count}: line too long").into());
        }
        if let Some(engine) = fast.as_mut() {
            numbers.clear();
            let fits = line.split_ascii_whitespace().all(|s| {
                // Parsing i64 alone accepts arbitrarily many leading zeros.
                if s.len() > MAX_DIGITS && digits(s).len() > MAX_DIGITS {
                    return false;
                }
                if let Ok(x) = s.parse::<i64>() {
                    numbers.push(x);
                    true
                } else {
                    false
                }
            });
            if fits {
                if let Some(values) = engine.run(&numbers, steps) {
                    for v in values {
                        writeln!(output, "{v}")?;
                    }
                    quick += 1;
                    continue;
                }
            }
        }
        let values = line
            .split_ascii_whitespace()
            .map(|s| {
                noesis_nvm::decimal::parse(s)
                    .ok_or_else(|| format!("row {count}: invalid decimal input or too many digits"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(bytes) = wide.as_mut().and_then(|w| w.run(&values, steps)) {
            output.write_all(bytes)?;
            promoted += 1;
            continue;
        }
        full.restart(values)
            .map_err(|e| format!("row {count}: {e}"))?;
        while !full.halted() {
            full.step()
                .map_err(|e| format!("row {count}, node {}: {e}", full.pc()))?;
        }
        output.write_all(full.output())?;
    }
    output.flush()?;
    if stats {
        let extra = if promoted > 0 {
            format!(",\"wide\":{promoted}")
        } else {
            String::new()
        };
        eprintln!(
            "{{\"rows\":{count},\"fast\":{quick}{extra},\"full\":{}}}",
            count - quick - promoted
        );
    }
    Ok(())
}
