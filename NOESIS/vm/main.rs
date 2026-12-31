use noesis_nvm::{toolchain::Unit, FastProgram, Limits, Machine, Program, Rights, MAX_BYTES};
use num_bigint::BigInt;
use num_traits::ToPrimitive;
use std::io::{Read, Write};

fn main() {
    if let Err(e) = run() {
        eprintln!("nvm: {e}");
        std::process::exit(2);
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let usage="nsrun FILE.ns|FILE.nsp|FILE.nsb|FILE.nsa|- [--input N] [--steps N] [--cells N] [--depth N] [--bits N] [--output N] [--builds N] [--allow-build] [--replace ID] [--stats] [--trace] [--verify] [--slow] [--no-opt for .ns]";
    let file = args.next().ok_or(usage)?;
    if file == "--help" {
        println!("{usage}");
        return Ok(());
    }
    let mut limits = Limits::default();
    let mut rights = Rights::default();
    let (mut stats, mut trace, mut verify) = (false, false, false);
    let mut slow = false;
    let mut optimize = true;
    let mut inputs = Vec::<BigInt>::new();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or("missing value");
        match flag.as_str() {
            "--steps" => limits.steps = value()?.parse()?,
            "--cells" => limits.cells = value()?.parse()?,
            "--depth" => limits.depth = value()?.parse()?,
            "--bits" => limits.bits = value()?.parse()?,
            "--output" => limits.output = value()?.parse()?,
            "--builds" => limits.builds = value()?.parse()?,
            "--input" => inputs.push(value()?.parse()?),
            "--replace" => {
                rights.replace.insert(value()?.parse()?);
            }
            "--allow-build" => rights.extend = true,
            "--stats" => stats = true,
            "--trace" => trace = true,
            "--slow" => slow = true,
            "--no-opt" => optimize = false,
            "--verify" => verify = true,
            _ => return Err(usage.into()),
        }
    }
    let unit = if file == "-" {
        if !optimize {
            return Err("--no-opt requires .ns source".into());
        }
        let mut bytes = Vec::new();
        std::io::stdin()
            .lock()
            .take((MAX_BYTES + 21) as u64)
            .read_to_end(&mut bytes)?;
        Unit::binary(Program::decode(&bytes)?)
    } else {
        Unit::load_with(std::path::Path::new(&file), optimize).map_err(|e| format!("{file}:{e}"))?
    };
    if verify {
        unit.report();
        return Ok(());
    }
    let program = unit.program;
    // Only the exact engine reports faults and per-node traces. No effect is
    // committed until a complete fast run succeeds.
    if !slow && !trace {
        if let Some((out, steps)) = try_fast(&program, &inputs, &limits).or_else(|| {
            let defaults = Limits::default();
            if limits.bits != defaults.bits || limits.output != defaults.output {
                return None;
            }
            let mut wide = noesis_nvm::wide::WideProgram::compile(&program)?;
            let out = wide.run(&inputs, limits.steps)?.to_owned();
            Some((out, wide.steps()))
        }) {
            std::io::stdout().lock().write_all(&out)?;
            if stats {
                eprintln!("{{\"steps\":{},\"peak_cells\":0,\"peak_depth\":0,\"output_bytes\":{},\"nodes\":{},\"builds\":0}}",
                          steps,out.len(),program.len());
            }
            return Ok(());
        }
    }
    let mut m = Machine::new(program, inputs, limits, rights)?;
    while !m.halted() {
        let id = m.pc();
        let origin = unit.origins.as_ref().and_then(|v| v.get(id as usize));
        let op = m.step().map_err(|e| {
            let prefix = origin
                .map(|o| format!("{file}:{}:{} (calls {:?}) ", o.loc.line, o.loc.col, o.calls))
                .unwrap_or_default();
            format!("{prefix}node {id}: {e}")
        })?;
        if trace {
            let extra = origin
                .map(|o| {
                    format!(
                        ",\"line\":{},\"col\":{},\"calls\":{:?}",
                        o.loc.line, o.loc.col, o.calls
                    )
                })
                .unwrap_or_default();
            eprintln!(
                "{{\"step\":{},\"node\":{},\"op\":{},\"next\":{}{}}}",
                m.stats().steps,
                id,
                op,
                m.pc(),
                extra
            );
        }
    }
    std::io::stdout().lock().write_all(m.output())?;
    if stats {
        let s = m.stats();
        eprintln!("{{\"steps\":{},\"peak_cells\":{},\"peak_depth\":{},\"output_bytes\":{},\"nodes\":{},\"builds\":{}}}",
        s.steps,s.peak_cells,s.peak_depth,m.output().len(),m.node_count(),s.builds);
    }
    Ok(())
}

fn try_fast(program: &Program, inputs: &[BigInt], limits: &Limits) -> Option<(Vec<u8>, u64)> {
    let defaults = Limits::default();
    if limits.bits != defaults.bits || limits.output != defaults.output {
        return None;
    }
    let numbers = inputs
        .iter()
        .map(ToPrimitive::to_i64)
        .collect::<Option<Vec<_>>>()?;
    let mut fast = FastProgram::compile(program)?;
    let mut result = Vec::new();
    for n in fast.run(&numbers, limits.steps)? {
        writeln!(result, "{n}").ok()?;
    }
    Some((result, fast.steps()))
}
