//! One bounded loader for the compiler, runner, batch runner and debugger.
use crate::compiler::{compile_mode, compile_with, Origin};
use crate::{formats, Program, MAX_BYTES};
use std::{fs::File, io::Read, path::Path};

pub struct Unit {
    pub program: Program,
    pub source: Option<Vec<u8>>,
    pub origins: Option<Vec<Origin>>,
    pub details: Option<String>,
}

impl Unit {
    pub fn binary(program: Program) -> Self {
        Self {
            program,
            source: None,
            origins: None,
            details: None,
        }
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::load_with(path, true)
    }
    pub fn load_with(path: &Path, optimize: bool) -> Result<Self, String> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let max = match ext.as_str() {
            "ns" => formats::MAX_SOURCE,
            "nsp" => formats::MAX_PACKAGE,
            "nsa" => formats::MAX_NSA,
            _ => MAX_BYTES + 20,
        };
        if !optimize && ext != "ns" {
            return Err("--no-opt is only for .ns source".into());
        }
        let mut raw = Vec::new();
        File::open(path)
            .map_err(|e| e.to_string())?
            .take((max + 1) as u64)
            .read_to_end(&mut raw)
            .map_err(|e| e.to_string())?;
        if raw.len() > max {
            return Err(format!("file exceeds {max} bytes"));
        }
        let (source, stored) = match ext.as_str() {
            "ns" => (raw, None),
            "nsp" => {
                let (s, p) = formats::unpack(&raw)?;
                (s, Some(p))
            }
            "nsa" => {
                return Ok(Self::binary(Program::assemble(
                    std::str::from_utf8(&raw).map_err(|_| "expected UTF-8 assembly")?,
                )?))
            }
            _ => return Ok(Self::binary(Program::decode(&raw)?)),
        };
        let mut c = compile_with(&source, optimize)?;
        if let Some(other) = stored {
            let original = other.encode()?;
            if c.program.encode()? != original {
                // Reproduce prior lowerings exactly, including their node IDs.
                if c.closed_sums > 0 {
                    c = compile_mode(&source, true, true, false)?;
                }
                if c.hoisted > 0 && c.program.encode()? != original {
                    c = compile_mode(&source, true, false, false)?;
                }
                if c.program.encode()? != original {
                    return Err(
                        "NSP source/graph mismatch. Recompile from the original source.".into(),
                    );
                }
            }
        }
        let details = format!(
            "source OK outputs=[{}] registers={} shared={} simplified={} hoisted={} closed_sums={}",
            c.outputs.join(", "),
            c.peak_registers,
            c.shared,
            c.simplified,
            c.hoisted,
            c.closed_sums
        );
        Ok(Self {
            program: c.program,
            source: Some(source),
            origins: Some(c.origins),
            details: Some(details),
        })
    }
    pub fn explain(&self) -> Result<String, String> {
        use std::fmt::Write;
        let origins = self
            .origins
            .as_ref()
            .ok_or("need a .ns or .nsp file for source locations")?;
        let asm = self.program.dump();
        let mut rows = asm.lines();
        let mut output = format!("{}\n", rows.next().unwrap());
        for (line, origin) in rows.zip(origins) {
            write!(output, "{line}  # {}:{}", origin.loc.line, origin.loc.col).unwrap();
            if !origin.calls.is_empty() {
                write!(output, " via {:?}", origin.calls).unwrap();
            }
            output.push('\n');
        }
        Ok(output)
    }
    pub fn report(&self) {
        let mut pending = vec![self.program.entry()];
        let mut seen = std::collections::HashSet::new();
        while let Some(id) = pending.pop() {
            if seen.insert(id) {
                let node = &self.program.nodes[&id];
                for (&role, x) in node.roles().iter().zip(node.arg) {
                    if role == b'e' {
                        pending.push(x);
                    }
                }
            }
        }
        println!(
            "NSB 1.0 OK nodes={} entry={} static_reach={}",
            self.program.len(),
            self.program.entry(),
            seen.len()
        );
        if let Some(info) = &self.details {
            println!("{info}")
        }
    }
}
