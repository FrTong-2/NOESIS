//! Long-lived benchmark worker. This reads NSB data, not executable source.
use noesis_nvm::{FastProgram, Limits, Machine, Program, Rights};
use num_bigint::BigInt;
use num_traits::ToPrimitive;
use std::hint::black_box;
use std::io::{self, BufRead, Write};
use std::time::Instant;

const STEPS: u64 = 1_000_000;

struct Row {
    answer: i64,
    args: Vec<i64>,
    wide: Vec<BigInt>,
}

fn batch<F: FnMut(&Row) -> i64>(rows: &[Row], repeats: usize, mut run: F) {
    let start = Instant::now();
    let mut answers = Vec::with_capacity(rows.len() * repeats);
    for _ in 0..repeats {
        for row in rows {
            answers.push(run(black_box(row)));
        }
    }
    let elapsed = start.elapsed().as_nanos();
    // Checking and formatting are outside the measured region, as in Python.
    let mut checksum = 0u64;
    for (i, &answer) in answers.iter().enumerate() {
        assert_eq!(answer, rows[i % rows.len()].answer, "wrong answer at {i}");
        checksum = checksum.wrapping_add((i as u64 + 1).wrapping_mul(answer as u64));
    }
    println!("{} {} {}", elapsed, answers.len(), checksum);
    io::stdout().flush().unwrap();
}

fn main() {
    let input = io::stdin();
    let mut lines = input.lock().lines().map(|s| s.unwrap());
    let header = lines.next().expect("expected output register and NSB");
    let (dst, hex) = header.split_once(' ').unwrap();
    let dst = dst.parse::<u8>().unwrap();
    assert_eq!(hex.len() % 2, 0);
    let bytes: Vec<_> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let p = Program::decode(&bytes).unwrap();
    let mut quick = FastProgram::compile(&p).expect("benchmark must use the fast path");
    let mut wide = Machine::new(p, vec![], Limits::default(), Rights::default()).unwrap();
    let mut rows = Vec::new();
    for line in lines.by_ref() {
        if line.is_empty() {
            break;
        }
        let mut values = line.split_whitespace().map(|s| s.parse::<i64>().unwrap());
        let answer = values.next().unwrap();
        let args: Vec<_> = values.collect();
        let big: Vec<BigInt> = args.iter().copied().map(BigInt::from).collect();
        wide.restart(big.clone()).unwrap();
        assert!(wide.resume(STEPS).unwrap());
        assert_eq!(wide.output(), format!("{answer}\n").as_bytes());
        assert_eq!(wide.register(dst).to_i64(), Some(answer));
        assert_eq!(quick.run(&args, STEPS).unwrap(), &[answer]);
        assert_eq!(quick.steps(), wide.stats().steps);
        rows.push(Row {
            answer,
            args,
            wide: big,
        });
    }
    assert!(!rows.is_empty());
    println!("ready");
    io::stdout().flush().unwrap();
    for command in lines {
        let (kind, count) = command.split_once(' ').unwrap();
        let count: usize = count.parse().unwrap();
        assert!(count > 0 && count <= 1_000_000 / rows.len());
        match kind {
            "fast" => batch(&rows, count, |row| {
                let out = quick.run(&row.args, STEPS).expect("unexpected fallback");
                assert_eq!(out.len(), 1);
                out[0]
            }),
            "bigint" => batch(&rows, count, |row| {
                wide.restart(row.wide.clone()).unwrap();
                assert!(wide.resume(STEPS).unwrap());
                wide.register(dst).to_i64().unwrap()
            }),
            _ => panic!("unexpected engine"),
        }
    }
}
