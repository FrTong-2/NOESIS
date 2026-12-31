//! Bounded integer I/O for batch and native runners. Unit tests compare
//! both directions against num-bigint's standard parser and formatter.
use num_bigint::{BigInt, Sign};
use std::io::Write;
use std::sync::OnceLock;

const INPUT_BASE: u64 = 10_000_000_000_000_000_000;

/// A 1234-digit token may exceed 4096 bits. Keep the extra limb until
/// the VM checks the exact bit length (including for unused inputs).
pub fn parse(token: &str) -> Option<BigInt> {
    let digits = token.strip_prefix(['+', '-']).unwrap_or(token).as_bytes();
    if digits.is_empty() || digits.len() > 1234 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if digits.len() <= 38 {
        return token.parse().ok();
    }
    let mut words = [0u64; 65];
    let mut count = 0;
    for group in digits.rchunks(19).rev() {
        let mut carry = group
            .iter()
            .fold(0u64, |v, &d| v * 10 + u64::from(d - b'0'));
        for word in &mut words[..count] {
            let v = (*word as u128) * (INPUT_BASE as u128) + carry as u128;
            *word = v as u64;
            carry = (v >> 64) as u64;
        }
        if carry != 0 {
            words[count] = carry;
            count += 1;
        }
    }
    let mut bytes = [0u8; 65 * 8];
    for (dst, word) in bytes.chunks_exact_mut(8).zip(&words[..count]) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    let sign = if token.starts_with('-') {
        Sign::Minus
    } else {
        Sign::Plus
    };
    Some(BigInt::from_bytes_le(sign, &bytes[..8 * count]))
}

// Each row stores 2^(64*i) as little-endian base 10^17 digits.
// At most 64 products and one carry enter a column. Since 64*10^17
// fits u64, all sums fit u128. 73 groups cover all 1234 decimal digits.
const BASE: u128 = 100_000_000_000_000_000;
const GROUPS: usize = 73;
type Powers = [[u64; GROUPS]; 64];
fn powers() -> &'static Powers {
    static TABLE: OnceLock<Powers> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut p = [[0; GROUPS]; 64];
        p[0][0] = 1;
        for i in 1..64 {
            let mut carry = 0;
            for j in 0..GROUPS {
                let value = ((p[i - 1][j] as u128) << 64) + carry;
                p[i][j] = (value % BASE) as u64;
                carry = value / BASE;
            }
        }
        p
    })
}

pub(crate) fn line(out: &mut Vec<u8>, n: &BigInt) {
    if n.bits() < 512 || n.bits() > 4096 {
        writeln!(out, "{n}").unwrap();
        return;
    }
    let mut acc = [0u128; GROUPS];
    let weights = powers();
    let mut size = 0;
    for (i, limb) in n.iter_u64_digits().enumerate() {
        // 2^640 < 10^193. Only the nonzero prefix can contribute.
        size = 1 + 193 * i / 170;
        for (digit, &weight) in acc[..size].iter_mut().zip(&weights[i]) {
            *digit += u128::from(limb) * u128::from(weight);
        }
    }
    let mut carry = 0;
    for d in &mut acc[..size] {
        let v = *d + carry;
        *d = v % BASE;
        carry = v / BASE;
    }
    while carry > 0 {
        acc[size] = carry % BASE;
        size += 1;
        carry /= BASE;
    }
    while acc[size - 1] == 0 {
        size -= 1;
    }
    if n.sign() == Sign::Minus {
        out.push(b'-');
    }
    write!(out, "{}", acc[size - 1] as u64).unwrap();
    for &v in acc[..size - 1].iter().rev() {
        let mut digits = [b'0'; 17];
        let mut value = v as u64;
        for d in digits.iter_mut().rev() {
            *d += (value % 10) as u8;
            value /= 10;
        }
        out.extend_from_slice(&digits);
    }
    out.push(b'\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decimal_matches_reference() {
        for bits in (1..=4096).step_by(7).chain([511, 512, 513, 4095, 4096]) {
            let n = BigInt::from(1) << (bits - 1) as usize;
            for x in [&n - 1u8, n.clone(), -&n, &n * 2u8 - 1u8] {
                let mut bytes = vec![];
                line(&mut bytes, &x);
                let s = x.to_string();
                assert_eq!(bytes, format!("{s}\n").as_bytes());
                assert_eq!(parse(&s), Some(x));
            }
        }
        for s in ["-", "+", "12_34", "1.2", "--1", "１２", "", " 1"] {
            assert!(parse(s).is_none());
        }
        for s in [
            "9".repeat(1234),
            format!("-{}", "0".repeat(1234)),
            format!("+{}42", "0".repeat(1232)),
        ] {
            assert_eq!(parse(&s), Some(s.parse().unwrap()));
        }
        assert_eq!(parse(&"0".repeat(1235)), None);
    }
}
