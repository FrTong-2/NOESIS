//! Optional ahead-of-time backend for small NSB programs. Rust source is
//! generated exclusively from validated numeric graph fields and fixed text.
//! Neither guest identifiers nor file names enter the compilation unit.
use crate::{Limits, Machine, Node, Program, Rights};
use num_traits::ToPrimitive;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX_NATIVE_NODES: usize = 2048;
const MAX_NATIVE_BYTES: usize = 128 << 10;

// Emit one instruction. A successor allows straight-line code generation to
// continue. Otherwise the instruction has already transferred control.
fn instruction(code: &mut String, node: &Node) -> Option<u32> {
    let [d, x, y, z] = node.arg;
    match node.op {
        0 => code.push_str("return Some(());\n"),
        1 => {
            writeln!(code, "r[{d}] = r[{d}].checked_add(1)?;").unwrap();
            return Some(x);
        }
        2 => writeln!(
            code,
            "if r[{d}] < 0 {{ return None; }}
             pc = if r[{d}] == 0 {{ {x} }} else {{ r[{d}] -= 1; {y} }};"
        )
        .unwrap(),
        3 => writeln!(code, "pc = {d};").unwrap(),
        4 => writeln!(code, "pc = if r[{d}] != 0 {{ {x} }} else {{ {y} }};").unwrap(),
        5 => {
            if let Some(n) = node.immediate.to_i64() {
                writeln!(code, "r[{d}] = {n}i64;").unwrap();
                return Some(y);
            }
            code.push_str("return None;\n");
        }
        6 => {
            writeln!(code, "r[{d}] = r[{x}];").unwrap();
            return Some(y);
        }
        7 => {
            writeln!(code, "r[{d}] = *inputs.next()?;").unwrap();
            return Some(x);
        }
        8 => {
            writeln!(
                code,
                "writeln!(out, \"{{}}\", r[{d}]).ok()?;
                             if out.len() > max_output {{ return None; }}"
            )
            .unwrap();
            return Some(x);
        }
        10..=12 => {
            let op = ["checked_add", "checked_sub", "checked_mul"][(node.op - 10) as usize];
            writeln!(code, "r[{d}] = r[{x}].{op}(r[{y}])?;").unwrap();
            return Some(z);
        }
        13 | 14 => {
            // The VM rounds toward negative infinity, including for a
            // negative divisor. Save both operands before writing an alias.
            let expr = if node.op == 13 {
                "a.checked_div(b)?.checked_sub(i64::from(floor))?"
            } else {
                "if floor { rem.checked_add(b)? } else { rem }"
            };
            writeln!(
                code,
                "{{ let (a,b) = (r[{x}],r[{y}]);
                    let rem = a.checked_rem(b)?;
                    let floor = rem != 0 && (rem < 0) != (b < 0);
                    r[{d}] = {expr}; }}"
            )
            .unwrap();
            return Some(z);
        }
        15..=19 => {
            let op = ["==", "<", "&", "|", "^"][(node.op - 15) as usize];
            writeln!(code, "r[{d}] = i64::from(r[{x}] {op} r[{y}]);").unwrap();
            return Some(z);
        }
        20 => {
            writeln!(code, "r[{d}] = i64::from(r[{x}] == 0);").unwrap();
            return Some(y);
        }
        _ => code.push_str("return None;\n"),
    }
    None
}

fn source(program: &Program) -> Result<String, String> {
    if program.len() > MAX_NATIVE_NODES {
        return Err("native code is limited to 2048 nodes, compile to .nsb instead".into());
    }
    let bytes = program.encode()?;
    if bytes.len() > MAX_NATIVE_BYTES {
        return Err("native code is limited to 128 KiB of NSB, compile to .nsb instead".into());
    }
    let mut code = String::from(
        "#![forbid(unsafe_code)]
         #![allow(unused)]
         use std::io::Write;
         fn guest(input: &[i64], out: &mut Vec<u8>, mut fuel: u64, max_output: usize) -> Option<()> {
            let mut r = [0i64; 256];
            let mut inputs = input.iter();\n",
    );
    writeln!(
        code,
        "let mut pc = {}u32; loop {{ match pc {{",
        program.entry()
    )
    .unwrap();
    // A basic block ends on a transfer or on entry into a block reachable
    // from a different predecessor. Sequential successors need no dispatch.
    let mut heads = BTreeSet::from([program.entry()]);
    for (&id, node) in &program.nodes {
        for (&role, target) in node.roles().iter().zip(node.arg) {
            if role == b'e' && (matches!(node.op, 2..=4) || Some(target) != id.checked_add(1)) {
                heads.insert(target);
            }
        }
    }
    let mut body = String::new();
    for &head in &heads {
        let mut id = head;
        let mut cost = 0;
        body.clear();
        loop {
            cost += 1;
            let Some(next) = instruction(&mut body, &program.nodes[&id]) else {
                break;
            };
            if heads.contains(&next) {
                writeln!(body, "pc = {next};").unwrap();
                break;
            }
            id = next;
        }
        writeln!(
            code,
            "{head} => {{ fuel = fuel.checked_sub({cost})?;\n{body}}}"
        )
        .unwrap();
    }
    code.push_str("_ => return None, } } }\n");
    writeln!(
        code,
        "fn main() {{ noesis_nvm::aot::launch(&{bytes:?}, guest); }}"
    )
    .unwrap();
    Ok(code)
}

fn dep_path(cmd: &mut Command, path: &Path) {
    let mut dep = OsString::from("dependency=");
    dep.push(path);
    cmd.arg("-L").arg(dep);
}

// Cargo can place dependencies together under deps/ or separately under
// build/<package>/<fingerprint>/out. Only look next to the compiler binary.
fn sdk(cmd: &mut Command, profile: &Path) -> Result<(), String> {
    let lib = profile.join("libnoesis_nvm.rlib");
    if !lib.is_file() {
        return Err(
            "missing native SDK next to nsc, run cargo build --release --locked --lib --bins"
                .into(),
        );
    }
    let mut link = OsString::from("noesis_nvm=");
    link.push(lib);
    cmd.arg("--extern").arg(link);
    let deps = profile.join("deps");
    if deps.is_dir() {
        dep_path(cmd, &deps);
    }
    if let Ok(packages) = fs::read_dir(profile.join("build")) {
        for package in packages.flatten() {
            if let Ok(versions) = fs::read_dir(package.path()) {
                for version in versions.flatten() {
                    let dir = version.path().join("out");
                    if dir.is_dir() {
                        dep_path(cmd, &dir);
                    }
                }
            }
        }
    }
    Ok(())
}

// A Cargo integration test may run a compiler in deps/ or in
// build/<package>/<fingerprint>/out instead of the exported executable.
fn profile_dir(bin: &Path) -> Result<&Path, String> {
    let dir = bin.parent().ok_or("cannot locate the compiler directory")?;
    if dir.join("libnoesis_nvm.rlib").is_file() {
        return Ok(dir);
    }
    if dir.ends_with("deps") {
        return Ok(dir.parent().unwrap_or(dir));
    }
    if dir.ends_with("out") {
        if let Some(build) = dir.ancestors().nth(3).filter(|p| p.ends_with("build")) {
            return Ok(build.parent().unwrap_or(dir));
        }
    }
    Ok(dir)
}

// Never pass the destination itself to rustc. A failed link cannot damage an
// existing file, and the final hard link commits only to an unused name.
struct Artifact(std::path::PathBuf);

impl Artifact {
    fn new(parent: &Path) -> Result<Self, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..32 {
            let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!(".nsc-{}-{suffix}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    return Ok(Self(
                        dir.join(format!("program{}", std::env::consts::EXE_SUFFIX)),
                    ))
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("cannot create linker directory: {e}")),
            }
        }
        Err("cannot reserve a unique linker directory".into())
    }

    fn publish(&self, target: &Path) -> io::Result<()> {
        match fs::hard_link(&self.0, target) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
            Err(_) => {}
        }
        // Filesystems such as exFAT may lack hard links. An exclusive create
        // keeps the same no-overwrite guarantee even if a file appeared mid-link.
        let mut input = fs::File::open(&self.0)?;
        let mut output = fs::File::create_new(target)?;
        let result = (|| {
            io::copy(&mut input, &mut output)?;
            output.flush()?;
            #[cfg(unix)]
            output.set_permissions(input.metadata()?.permissions())?;
            Ok(())
        })();
        if result.is_err() {
            drop(output);
            let _ = fs::remove_file(target);
        }
        result
    }
}

impl Drop for Artifact {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        #[cfg(windows)]
        let _ = fs::remove_file(self.0.with_extension("pdb"));
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}

/// Link a standalone executable with the same NVM used by the compiler.
/// Existing output names, including symbolic links, are never replaced.
pub fn build(program: &Program, output: &Path) -> Result<(), String> {
    let target = std::path::absolute(output).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    if !target
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err("native output must be an .exe file on Windows".into());
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Err(format!("output already exists: {}", target.display()));
    }
    let code = source(program)?;
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    let profile = profile_dir(&own)?;
    let mut cmd = Command::new("rustc");
    sdk(&mut cmd, profile)?;
    let artifact = Artifact::new(target.parent().ok_or("missing output directory")?)?;
    cmd.args([
        "--edition=2021",
        "--crate-name",
        "noesis_guest",
        "-O",
        "-C",
        "strip=symbols",
        "-o",
    ])
    .arg(&artifact.0)
    .arg("-")
    .stdin(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("cannot start rustc: {e}"))?;
    let sent = child.stdin.take().unwrap().write_all(code.as_bytes());
    let result = child.wait_with_output().map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(format!(
            "rustc failed: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    sent.map_err(|e| e.to_string())?;
    artifact.publish(&target).map_err(|e| {
        format!(
            "cannot create standalone executable {}: {e}",
            target.display()
        )
    })
}

type Guest = fn(&[i64], &mut Vec<u8>, u64, usize) -> Option<()>;

struct Runner<'a> {
    graph: &'a [u8],
    guest: Guest,
    numbers: Vec<i64>,
    buffer: Vec<u8>,
    wide: Option<crate::wide::WideProgram>,
    full: Option<Machine>,
}

impl Runner<'_> {
    fn row<'a>(
        &mut self,
        args: impl Iterator<Item = &'a str> + Clone,
        output: &mut impl Write,
    ) -> Result<(), String> {
        self.numbers.clear();
        self.buffer.clear();
        let mut fits = true;
        for arg in args.clone() {
            let digits = arg.strip_prefix(['+', '-']).unwrap_or(arg);
            if digits.is_empty()
                || digits.len() > 1234
                || !digits.bytes().all(|b| b.is_ascii_digit())
            {
                return Err("invalid decimal input or too many digits".into());
            }
            if let Ok(x) = arg.parse::<i64>() {
                self.numbers.push(x);
            } else {
                fits = false;
            }
        }
        let limits = Limits::default();
        if fits
            && (self.guest)(&self.numbers, &mut self.buffer, limits.steps, limits.output).is_some()
        {
            return output.write_all(&self.buffer).map_err(|e| e.to_string());
        }
        // A failed attempt cannot publish partial output. Decode once, only
        // when a row actually needs precise wide arithmetic or a diagnostic.
        if self.full.is_none() {
            let program = Program::decode(self.graph)?;
            self.wide = crate::wide::WideProgram::compile(&program);
            self.full = Some(Machine::new(program, vec![], limits, Rights::default())?);
        }
        let full = self.full.as_mut().unwrap();
        let numbers = args
            .map(|s| crate::decimal::parse(s).ok_or("integer expected"))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(bytes) = self
            .wide
            .as_mut()
            .and_then(|w| w.run(&numbers, Limits::default().steps))
        {
            return output.write_all(bytes).map_err(|e| e.to_string());
        }
        full.restart(numbers)?;
        while !full.halted() {
            full.step()
                .map_err(|e| format!("node {}: {e}", full.pc()))?;
        }
        output.write_all(full.output()).map_err(|e| e.to_string())
    }

    fn run(&mut self) -> Result<(), String> {
        let mut args = std::env::args_os().skip(1);
        let mut values = Vec::new();
        let mut batch = false;
        let usage = "usage: PROGRAM [--input INTEGER ...] | PROGRAM --batch";
        while let Some(flag) = args.next() {
            if flag == "--help" {
                println!("{usage}");
                return Ok(());
            } else if !batch && flag == "--input" {
                values.push(args.next().ok_or(usage)?.into_string().map_err(|_| usage)?);
            } else if !batch && values.is_empty() && flag == "--batch" {
                batch = true;
            } else {
                return Err(usage.into());
            }
        }
        let mut output = io::BufWriter::new(io::stdout().lock());
        if batch {
            const MAX_ROW: u64 = 1 << 20;
            let mut input = io::stdin().lock();
            let mut line = String::new();
            for i in 1u64.. {
                line.clear();
                let len = (&mut input)
                    .take(MAX_ROW + 1)
                    .read_line(&mut line)
                    .map_err(|e| format!("row {i}: {e}"))?;
                if len == 0 {
                    break;
                }
                if len as u64 > MAX_ROW {
                    return Err(format!("row {i}: line too long"));
                }
                self.row(line.split_ascii_whitespace(), &mut output)
                    .map_err(|e| format!("row {i}: {e}"))?;
            }
        } else {
            self.row(values.iter().map(String::as_str), &mut output)?;
        }
        output.flush().map_err(|e| e.to_string())
    }
}

/// Runtime entry point called by the generated executable.
#[doc(hidden)]
pub fn launch(graph: &[u8], guest: Guest) {
    let mut runner = Runner {
        graph,
        guest,
        numbers: vec![],
        buffer: vec![],
        wide: None,
        full: None,
    };
    if let Err(error) = runner.run() {
        eprintln!("noesis: {error}");
        std::process::exit(2);
    }
}
