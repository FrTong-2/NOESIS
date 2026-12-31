//! Standalone compiler and inspection tools.
use noesis_nvm::{aot, formats, inspect, toolchain::Unit};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const HELP: &str = "NOESIS native compiler
  nsc build  FILE.ns|FILE.nsp|FILE.nsa -o FILE.nsb [--no-opt for .ns]
  nsc build  FILE.ns -o FILE.nsp
  nsc native FILE.ns -o PROGRAM.exe   (requires the local Rust SDK)
  nsc check  FILE
  nsc dump   FILE [--source | --explain] [-o PATH]
  nsc graph  FILE [--format svg|dot] [-o PATH]
  nsc debug  FILE [--input N] [--command COMMAND] [--no-opt for .ns]
  nsrun      FILE [--input N ...] [--stats] [--trace]
  nsbatch    FILE [--stats]";

fn main() {
    if let Err(e) = run() {
        eprintln!("nsc: {e}");
        std::process::exit(2);
    }
}
fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let op = args.next().unwrap_or_else(|| "--help".into());
    if op == "--version" {
        println!("NOESIS {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if op == "--help" || op == "-h" {
        println!("{HELP}");
        return Ok(());
    }
    let path = PathBuf::from(args.next().ok_or(HELP)?);
    if path == Path::new("--help") {
        println!("{HELP}");
        return Ok(());
    }
    if op == "debug" {
        return debug(&path, args);
    }
    let mut output = None;
    let mut mode = String::new();
    let mut dot = false;
    let mut optimize = true;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--no-opt"
                if matches!(op.as_str(), "build" | "check" | "dump" | "graph" | "native") =>
            {
                optimize = false
            }
            "-o" if output.is_none() && op != "check" => {
                output = Some(PathBuf::from(args.next().ok_or(HELP)?))
            }
            "--source" | "--explain" if op == "dump" && mode.is_empty() => mode = flag,
            "--format" if op == "graph" => {
                dot = match args.next().as_deref() {
                    Some("dot") => true,
                    Some("svg") => false,
                    _ => return Err(HELP.into()),
                }
            }
            _ => return Err(format!("unknown or conflicting option {flag}\n{HELP}").into()),
        }
    }
    if let Some(p) = &output {
        if p.exists()
            && (p.canonicalize()? == path.canonicalize()? || fs::symlink_metadata(p)?.is_symlink())
        {
            return Err("refusing to overwrite input or symlink".into());
        }
    }
    if !optimize && output.as_deref().is_some_and(|p| ext(p) == "nsp") {
        return Err("archive the default lowering, use .nsb for --no-opt".into());
    }
    let unit = Unit::load_with(&path, optimize).map_err(|e| format!("{}:{e}", path.display()))?;
    let bytes = match op.as_str() {
        "check" => {
            unit.report();
            return Ok(());
        }
        "native" => {
            let out = output.ok_or(HELP)?;
            aot::build(&unit.program, &out)?;
            return Ok(());
        }
        "build" => match ext(output.as_ref().ok_or(HELP)?).as_str() {
            "nsp" => formats::pack(
                unit.source
                    .as_deref()
                    .ok_or("NSP requires original source")?,
                &unit.program,
            )?,
            "nsb" => unit.program.encode()?,
            _ => return Err("build output must end in .nsb or .nsp".into()),
        },
        "dump" => match mode.as_str() {
            "--source" => unit
                .source
                .ok_or("NSB has no original source. Use .ns or .nsp")?,
            "--explain" => unit.explain()?.into_bytes(),
            _ => unit.program.dump().into_bytes(),
        },
        "graph" => inspect::graph(&unit.program, unit.origins.as_deref(), dot)?.into_bytes(),
        _ => return Err(HELP.into()),
    };
    if let Some(out) = output {
        fs::write(out, bytes)?;
    } else {
        io::stdout().lock().write_all(&bytes)?;
    }
    Ok(())
}

fn debug(
    path: &Path,
    mut args: impl Iterator<Item = String>,
) -> Result<(), Box<dyn std::error::Error>> {
    use noesis_nvm::{Limits, Rights};
    let mut limits = Limits::default();
    let mut rights = Rights::default();
    let mut inputs = Vec::new();
    let mut commands = Vec::new();
    let mut optimize = true;
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or("missing option value");
        match flag.as_str() {
            "--command" => commands.push(value()?),
            "--no-opt" => optimize = false,
            "--input" => inputs.push(value()?.parse()?),
            "--steps" => limits.steps = value()?.parse()?,
            "--cells" => limits.cells = value()?.parse()?,
            "--bits" => limits.bits = value()?.parse()?,
            "--output" => limits.output = value()?.parse()?,
            "--builds" => limits.builds = value()?.parse()?,
            "--depth" => limits.depth = value()?.parse()?,
            "--allow-build" => rights.extend = true,
            "--replace" => {
                rights.replace.insert(value()?.parse()?);
            }
            _ => return Err(format!("unknown option {flag}").into()),
        }
    }
    let unit = Unit::load_with(path, optimize)?;
    noesis_nvm::debug::debug(
        unit.program,
        unit.source.as_deref(),
        unit.origins.as_deref(),
        inputs,
        limits,
        rights,
        commands,
    )?;
    Ok(())
}
