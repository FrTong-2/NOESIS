//! Canonical NSB writer, NSA projection and source-preserving NSP archives.
//! NSP decoding validates the two parts independently. Only the compiler can
//! check that this particular source and executable describe the same graph.
use super::{Node, Program, MAX_BITS, MAX_BYTES, MAX_NODES};
use flate2::{write::ZlibEncoder, Compression, Decompress, FlushDecompress, Status};
use num_bigint::{BigInt, Sign};
use num_traits::ToPrimitive;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::OnceLock;

const HEADER: usize = 20;
const MAX_NSB: usize = HEADER + MAX_BYTES;
pub const MAX_SOURCE: usize = 1 << 20;
pub const MAX_PACKAGE: usize = HEADER + MAX_SOURCE + MAX_NSB;
pub const MAX_NSA: usize = 16 << 20;

fn names() -> &'static [&'static str] {
    static NAMES: OnceLock<Vec<&str>> = OnceLock::new();
    NAMES.get_or_init(|| {
        include_str!("../noesis/isa.tsv")
            .lines()
            .map(|s| s.split_once(' ').unwrap().0)
            .collect()
    })
}

fn checksum(bytes: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(&bytes[..16]);
    h.update(&bytes[HEADER..]);
    h.finalize()
}

fn seal(frame: &mut [u8]) {
    let crc = checksum(frame);
    frame[16..HEADER].copy_from_slice(&crc.to_le_bytes());
}

fn write_id(out: &mut Vec<u8>, mut n: u32) {
    while n >= 128 {
        out.push((n as u8) | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

fn write_literal(out: &mut Vec<u8>, value: &BigInt) {
    let mut zig = value.magnitude() << 1usize;
    if value.sign() == Sign::Minus {
        zig -= 1u8;
    }
    let digits = zig.to_radix_le(128);
    for (i, d) in digits.iter().enumerate() {
        out.push(if i + 1 < digits.len() { *d | 128 } else { *d });
    }
}

fn decimal(word: &str) -> Result<BigInt, &'static str> {
    // Check syntax before BigInt parsing (which permits misplaced underscores).
    // Bound the significant digits first so hostile tokens cannot trigger
    // quadratic arithmetic. Leading zeros need no arbitrary-precision work.
    let digits = word.strip_prefix(['-', '+']).unwrap_or(word);
    let mut significant = String::new();
    let mut last_digit = false;
    for byte in digits.bytes() {
        if byte == b'_' && last_digit {
            last_digit = false;
            continue;
        }
        if !byte.is_ascii_digit() {
            return Err("expected decimal integer");
        }
        last_digit = true;
        if byte != b'0' || !significant.is_empty() {
            if significant.len() >= 1234 {
                return Err("integer exceeds 4096 bits");
            }
            significant.push(byte as char);
        }
    }
    if !last_digit {
        return Err("expected decimal integer");
    }
    if significant.is_empty() {
        return Ok(BigInt::ZERO);
    }
    let n = significant
        .parse::<BigInt>()
        .map_err(|_| "invalid integer")?;
    if n.bits() > MAX_BITS {
        return Err("integer exceeds 4096 bits");
    }
    Ok(if word.starts_with('-') { -n } else { n })
}

fn node_id(field: &str) -> Result<u32, &'static str> {
    decimal(field)?.to_u32().ok_or("invalid node ID")
}

fn assemble_line(
    raw: &str,
    entry: &mut Option<u32>,
    nodes: &mut HashMap<u32, Node>,
) -> Result<(), &'static str> {
    let mut fields = raw.split('#').next().unwrap().split_whitespace();
    let Some(first) = fields.next() else {
        return Ok(());
    };
    if first == "@" {
        let id = fields.next().ok_or("missing entry ID")?;
        if entry.is_some() || fields.next().is_some() {
            return Err("expected a single @ entry");
        }
        *entry = Some(node_id(id)?);
        return Ok(());
    }
    let id = node_id(first)?;
    if nodes.contains_key(&id) {
        return Err("duplicate node ID");
    }
    if nodes.len() >= MAX_NODES {
        return Err("too many nodes");
    }
    let mnemonic = fields.next().ok_or("missing opcode")?;
    let op = names()
        .iter()
        .position(|s| mnemonic.eq_ignore_ascii_case(s))
        .ok_or("unknown opcode")?;
    let mut n = Node::new(op as u8)?;
    for (j, &role) in n.roles().iter().enumerate() {
        let field = fields.next().ok_or("missing operand")?;
        match role {
            b'k' => n.immediate = decimal(field)?,
            b'e' => n.arg[j] = node_id(field)?,
            _ => n.arg[j] = u32::from(decimal(field)?.to_u8().ok_or("invalid register")?),
        }
    }
    if fields.next().is_some() {
        return Err("unexpected operand");
    }
    nodes.insert(id, n);
    Ok(())
}

impl Program {
    fn sorted_nodes(&self) -> Vec<(u32, &Node)> {
        let mut nodes: Vec<_> = self.nodes.iter().map(|(&id, n)| (id, n)).collect();
        nodes.sort_unstable_by_key(|item| item.0);
        nodes
    }

    /// Canonical NSB 1.0, including minimal base-128 fields and frame CRC.
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let mut raw = Vec::with_capacity(HEADER + self.len() * 6);
        raw.extend_from_slice(b"NSB\x1a\x01\0\0\0");
        raw.resize(HEADER, 0);
        for (id, n) in self.sorted_nodes() {
            write_id(&mut raw, id);
            raw.push(n.op);
            for (&role, arg) in n.roles().iter().zip(n.arg) {
                match role {
                    b'k' => write_literal(&mut raw, &n.immediate),
                    b'e' => write_id(&mut raw, arg),
                    _ => raw.push(arg as u8),
                }
            }
            if raw.len() > MAX_NSB {
                return Err("NSB payload exceeds 4 MiB".into());
            }
        }
        let len = (raw.len() - HEADER) as u32;
        raw[8..12].copy_from_slice(&len.to_le_bytes());
        raw[12..16].copy_from_slice(&self.entry.to_le_bytes());
        seal(&mut raw);
        Ok(raw)
    }

    /// Canonical NSA projection. Original source comments live in NSP.
    pub fn dump(&self) -> String {
        let mut out = format!("@ {}\n", self.entry);
        let names = names();
        for (id, n) in self.sorted_nodes() {
            write!(out, "{} {}", id, names[n.op as usize]).unwrap();
            for (&role, arg) in n.roles().iter().zip(n.arg) {
                if role == b'k' {
                    write!(out, " {}", n.immediate).unwrap();
                } else {
                    write!(out, " {arg}").unwrap();
                }
            }
            out.push('\n');
        }
        out
    }

    /// Assemble the low-level, explicit-edge projection without executing it.
    pub fn assemble(text: &str) -> Result<Self, String> {
        if text.len() > MAX_NSA {
            return Err("NSA input exceeds 16 MiB".into());
        }
        let mut entry = None;
        let mut nodes = HashMap::new();
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let normalized = text.replace("\r\n", "\n");
        for (i, line) in normalized.split(['\n', '\r']).enumerate() {
            assemble_line(line, &mut entry, &mut nodes)
                .map_err(|e| format!("line {}: {e}", i + 1))?;
        }
        Self::from_nodes(entry.ok_or("missing @ entry")?, nodes).map_err(String::from)
    }
}

fn validate_source(source: &[u8]) -> Result<(), String> {
    if source.len() > MAX_SOURCE {
        return Err("NSP source exceeds 1 MiB".into());
    }
    std::str::from_utf8(source)
        .map(|_| ())
        .map_err(|e| format!("invalid UTF-8 at source byte {}", e.valid_up_to()))
}

/// Preserve source bytes verbatim alongside the canonical graph. The stream
/// uses the standard zlib wrapper only when it saves space.
pub fn pack(source: &[u8], program: &Program) -> Result<Vec<u8>, String> {
    validate_source(source)?;
    let nsb = program.encode()?;
    let size = source.len() + nsb.len();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(source).map_err(|e| e.to_string())?;
    encoder.write_all(&nsb).map_err(|e| e.to_string())?;
    let compressed = encoder.finish().map_err(|e| e.to_string())?;
    let use_zip = compressed.len() < size;
    let mut raw = Vec::with_capacity(HEADER + compressed.len().min(size));
    raw.extend_from_slice(b"NSP\x1a\x01\0");
    raw.extend_from_slice(&u16::from(use_zip).to_le_bytes());
    raw.extend_from_slice(&(source.len() as u32).to_le_bytes());
    raw.extend_from_slice(&(nsb.len() as u32).to_le_bytes());
    raw.resize(HEADER, 0);
    if use_zip {
        raw.extend_from_slice(&compressed);
    } else {
        raw.extend_from_slice(source);
        raw.extend_from_slice(&nsb);
    }
    seal(&mut raw);
    Ok(raw)
}

fn inflate(data: &[u8], size: usize) -> Result<Vec<u8>, String> {
    if data.len() <= 6 || data.len() >= size || data[0] != 0x78 || data[1] & 0x20 != 0 {
        return Err("invalid NSP compression header or length".into());
    }
    let mut stream = Decompress::new(true);
    // A single bounded finish call with one spare byte detects excess output,
    // missing Adler-32, trailing bytes and concatenated streams.
    let mut out = vec![0; size + 1];
    let status = stream
        .decompress(data, &mut out, FlushDecompress::Finish)
        .map_err(|_| "invalid NSP zlib stream")?;
    if status != Status::StreamEnd
        || stream.total_in() != data.len() as u64
        || stream.total_out() != size as u64
    {
        return Err("NSP length mismatch, truncated or trailing stream".into());
    }
    out.truncate(size);
    Ok(out)
}

/// Decode an NSP 1.0 archive with bounded input and output sizes.
pub fn unpack(raw: &[u8]) -> Result<(Vec<u8>, Program), String> {
    if !(HEADER..=MAX_PACKAGE).contains(&raw.len()) {
        return Err("invalid NSP size".into());
    }
    if &raw[..6] != b"NSP\x1a\x01\0" || raw[6] > 1 || raw[7] != 0 {
        return Err("invalid NSP magic, version or flags".into());
    }
    let word = |start: usize| u32::from_le_bytes(raw[start..start + 4].try_into().unwrap());
    let src_len = word(8) as usize;
    let nsb_len = word(12) as usize;
    if src_len > MAX_SOURCE || !(HEADER + 2..=MAX_NSB).contains(&nsb_len) {
        return Err("NSP section size out of range".into());
    }
    if checksum(raw) != word(16) {
        return Err("NSP CRC mismatch".into());
    }
    let size = src_len + nsb_len;
    let payload = &raw[HEADER..];
    let plain;
    let data = if raw[6] == 1 {
        plain = inflate(payload, size)?;
        &plain[..]
    } else if payload.len() == size {
        payload
    } else {
        return Err("NSP payload length mismatch".into());
    };
    let (source, nsb) = data.split_at(src_len);
    validate_source(source)?;
    Ok((source.to_vec(), Program::decode(nsb)?))
}
