//! Debug an NVM computation at committed node boundaries.
//! Checkpoints contain the original graph, input and a replay ordinal, never
//! executable commands, mutable machine state, permissions or resource limits.
use crate::{compiler::Origin, Limits, Machine, Program, Rights};
use num_bigint::BigInt;
use num_traits::Zero;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read, Write};

const HELP: &str = "step [N] | next | continue | break ID | break line N | state | list | source | save PATH | restore PATH | quit";
type Res<T> = Result<T, String>;

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 15) as usize] as char);
    }
    s
}

struct Debugger<'a> {
    original: Program,
    machine: Machine,
    source: Option<&'a [u8]>,
    origins: Option<&'a [Origin]>,
    nodes: BTreeSet<u32>,
    lines: BTreeSet<usize>,
}

impl Debugger<'_> {
    fn origin(&self) -> Option<&Origin> {
        self.origins?.get(self.machine.pc() as usize)
    }

    // JSON state mirrors the reference debugger. Only numeric keys and
    // values, booleans, fixed strings and hex bytes reach this formatter.
    fn state(&self) -> String {
        let m = &self.machine;
        let mut memory: Vec<_> = m.mem.iter().collect();
        memory.sort_unstable_by_key(|(id, _)| **id);
        let memory = memory
            .iter()
            .map(|(id, n)| format!("\"{id}\": {n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let registers = m
            .reg
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.is_zero())
            .map(|(id, n)| format!("\"{id}\": {n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut pending: Vec<_> = m.pending.iter().collect();
        pending.sort_unstable_by_key(|(id, _)| **id);
        let pending = pending
            .into_iter()
            .map(|(id, n)| {
                let words = n.words(*id);
                format!("\"{id}\": {:?}", &words[1..])
            })
            .collect::<Vec<_>>()
            .join(", ");
        let source = match self.origin() {
            Some(o) => format!(
                ", \"source\": {{\"line\": {}, \"col\": {}, \"calls\": {:?}}}",
                o.loc.line, o.loc.col, o.calls
            ),
            None => String::new(),
        };
        format!(
            concat!(
                "{{\"pc\": {}, \"halted\": {}, \"steps\": {}, \"registers\": {{{}}}, ",
                "\"memory\": {{{}}}, \"stack\": {:?}, \"pending\": {{{}}}, \"cursor\": {}, ",
                "\"output_hex\": \"{}\", \"output_bytes\": {}, \"nodes\": {}, ",
                "\"builds\": {}, \"peak_cells\": {}, \"peak_depth\": {}{}}}"
            ),
            m.pc(),
            m.halted(),
            m.stats.steps,
            registers,
            memory,
            m.stack,
            pending,
            m.cursor,
            hex(m.output()),
            m.output.len(),
            m.node_count(),
            m.stats.builds,
            m.stats.peak_cells,
            m.stats.peak_depth,
            source
        )
    }

    fn source_listing(&self) -> Res<String> {
        let line = self
            .origin()
            .ok_or("no source location for this node")?
            .loc
            .line;
        let text = std::str::from_utf8(self.source.ok_or("source unavailable")?)
            .map_err(|_| "invalid UTF-8 source")?;
        let text = text
            .strip_prefix('\u{feff}')
            .unwrap_or(text)
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let mut listing = String::new();
        for (i, raw) in text.lines().enumerate() {
            let mark = if line == i + 1 { ">" } else { " " };
            // Prevent terminal control sequences from source comments.
            let printable: String = raw
                .chars()
                .map(|c| {
                    if c.is_control() && c != '\t' {
                        '�'
                    } else {
                        c
                    }
                })
                .collect();
            listing.push_str(&format!("{mark} {} {printable}\n", i + 1));
        }
        Ok(listing)
    }

    fn advance(&mut self) -> Res<()> {
        self.machine.step().map(|_| ()).map_err(|reason| {
            let location = self
                .origin()
                .map_or(String::new(), |o| format!("{}:{}: ", o.loc.line, o.loc.col));
            format!("{location}node {}: {reason}", self.machine.pc())
        })
    }

    fn run(&mut self, next_line: bool) -> Res<()> {
        if next_line && self.origin().is_none() {
            return Err("next requires .ns or .nsp source".into());
        }
        while !self.machine.halted() {
            let prior = self.machine.pc();
            let last_line = self.origin().map(|o| o.loc.line);
            self.advance()?;
            if self.nodes.contains(&self.machine.pc()) {
                break;
            }
            if let Some(o) = self.origin() {
                // Stop on entry, including the next iteration of a single-line loop.
                let entered = Some(o.loc.line) != last_line || self.machine.pc() <= prior;
                if entered && (next_line || self.lines.contains(&o.loc.line)) {
                    break;
                }
            }
        }
        Ok(())
    }

    // Match the canonical JSON emitted by noesis.cli.debugger. Compare the
    // exact immutable portions before reading the only variable, the step count.
    fn replay_parts(&self) -> Res<(String, String)> {
        let encoded = hex(&self.original.encode()?);
        Ok((
            format!("{{\"nsb\": \"{encoded}\", \"steps\": "),
            format!(", \"inputs\": {:?}}}", self.machine.input),
        ))
    }

    fn save(&self, path: &str) -> Res<()> {
        let (prefix, suffix) = self.replay_parts()?;
        let mut f = File::create_new(path).map_err(|e| format!("cannot create checkpoint: {e}"))?;
        write!(f, "{prefix}{}{suffix}", self.machine.stats.steps).map_err(|e| e.to_string())
    }
    fn restore(&mut self, path: &str) -> Res<()> {
        let (prefix, suffix) = self.replay_parts()?;
        let mut text = String::new();
        File::open(path)
            .map_err(|e| e.to_string())?
            .take((prefix.len() + suffix.len() + 21) as u64)
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())?;
        let raw = text
            .strip_prefix(&prefix)
            .and_then(|s| s.strip_suffix(&suffix))
            .ok_or("invalid checkpoint or wrong program or inputs")?;
        let steps = raw
            .parse::<u64>()
            .map_err(|_| "invalid checkpoint ordinal")?;
        let m = &self.machine;
        if steps.to_string() != raw || steps > m.limits.steps {
            return Err("invalid checkpoint ordinal".into());
        }
        let mut replay = Machine::new(
            self.original.clone(),
            m.input.clone(),
            m.limits.clone(),
            m.rights.clone(),
        )?;
        replay.resume(steps).map_err(|e| format!("replay: {e}"))?;
        if replay.stats.steps != steps {
            return Err("unreachable checkpoint ordinal".into());
        }
        self.machine = replay;
        Ok(())
    }

    fn command(&mut self, cmd: &str, out: &mut dyn Write) -> Res<bool> {
        let cmd = cmd.trim();
        let (verb, rest) = cmd.split_once(char::is_whitespace).unwrap_or((cmd, ""));
        let arg = rest.trim();
        let mut info = String::new();
        match verb {
            "q" | "quit" => return Ok(false),
            "s" | "step" | "" => {
                let count = if arg.is_empty() {
                    1
                } else {
                    arg.parse::<u64>()
                        .map_err(|_| "step requires a non-negative count")?
                };
                for _ in 0..count {
                    if self.machine.halted() {
                        break;
                    }
                    self.advance()?;
                }
            }
            "c" | "continue" if arg.is_empty() => self.run(false)?,
            "n" | "next" if arg.is_empty() => self.run(true)?,
            "break" => {
                if let Some(number) = arg.strip_prefix("line ") {
                    let n = number
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| "break line requires a source line number")?;
                    if !self
                        .origins
                        .is_some_and(|origins| origins.iter().any(|o| o.loc.line == n))
                    {
                        return Err("no executable node on that line".into());
                    }
                    if !self.lines.remove(&n) {
                        self.lines.insert(n);
                    }
                    info = format!(
                        "line breakpoints {:?}\n",
                        self.lines.iter().collect::<Vec<_>>()
                    );
                } else {
                    let id = arg
                        .parse::<u32>()
                        .map_err(|_| "break requires a node ID or line N")?;
                    if !self.nodes.remove(&id) {
                        self.nodes.insert(id);
                    }
                    info = format!("breakpoints {:?}\n", self.nodes.iter().collect::<Vec<_>>());
                }
            }
            "p" | "state" if arg.is_empty() => (),
            "source" if arg.is_empty() => info = self.source_listing()?,
            "list" if arg.is_empty() => info = self.machine.program.dump(),
            "save" if !arg.is_empty() => self.save(arg)?,
            "restore" if !arg.is_empty() => self.restore(arg)?,
            "help" | "?" => {
                writeln!(out, "{HELP}").map_err(|e| e.to_string())?;
                return Ok(true);
            }
            _ => return Err(format!("invalid command. {HELP}")),
        }
        writeln!(out, "{info}{}", self.state()).map_err(|e| e.to_string())?;
        Ok(true)
    }
}

/// Scripted failures return an error. Interactive failures leave the current
/// machine available for inspection, including the failing node.
pub fn debug(
    program: Program,
    source: Option<&[u8]>,
    origins: Option<&[Origin]>,
    inputs: Vec<BigInt>,
    limits: Limits,
    rights: Rights,
    commands: Vec<String>,
) -> Res<()> {
    let machine = Machine::new(program.clone(), inputs, limits, rights)?;
    let mut debugger = Debugger {
        original: program,
        machine,
        source,
        origins,
        nodes: BTreeSet::new(),
        lines: BTreeSet::new(),
    };
    let mut out = io::stdout().lock();
    writeln!(out, "{}", debugger.state()).map_err(|e| e.to_string())?;
    if !commands.is_empty() {
        for cmd in commands {
            if !debugger.command(&cmd, &mut out)? {
                break;
            }
        }
    } else {
        let mut cmd = String::new();
        loop {
            write!(out, "nsdebug> ")
                .and_then(|_| out.flush())
                .map_err(|e| e.to_string())?;
            cmd.clear();
            if io::stdin().read_line(&mut cmd).map_err(|e| e.to_string())? == 0 {
                break;
            }
            match debugger.command(&cmd, &mut out) {
                Ok(false) => break,
                Ok(true) => (),
                Err(e) => eprintln!("{e}"),
            }
        }
    }
    Ok(())
}
