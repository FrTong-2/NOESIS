use noesis_nvm::{FastProgram, Limits, Machine, Program, Rights};
use std::io::Write;
use std::process::{Command, Output, Stdio};

// Tiny NSB fixtures use sequential, single-byte node IDs.
fn frame(rows: &[&[u8]]) -> Vec<u8> {
    let mut payload = Vec::new();
    for (id, row) in rows.iter().enumerate() {
        assert!(id < 128);
        payload.push(id as u8);
        payload.extend_from_slice(row);
    }
    let mut bytes = b"NSB\x1a\x01\0\0\0".to_vec();
    bytes.extend((payload.len() as u32).to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    let mut crc = crc32fast::Hasher::new();
    crc.update(&bytes);
    crc.update(&payload);
    bytes.extend(crc.finalize().to_le_bytes());
    bytes.extend(payload);
    bytes
}

fn compare(bytes: &[u8], cases: &[&[i64]]) {
    let p = Program::decode(bytes).unwrap();
    let mut quick = FastProgram::compile(&p).unwrap();
    for &args in cases {
        let input = args.iter().copied().map(Into::into).collect();
        let mut slow =
            Machine::new(p.clone(), input, Limits::default(), Rights::default()).unwrap();
        assert!(slow.resume(1000).unwrap());
        let expected: Vec<i64> = std::str::from_utf8(slow.output())
            .unwrap()
            .lines()
            .map(|line| line.parse().unwrap())
            .collect();
        let steps = slow.stats().steps;
        assert!(quick.run(args, steps - 1).is_none());
        assert_eq!(quick.steps(), 0);
        assert_eq!(
            quick.run(args, steps),
            Some(expected.as_slice()),
            "{args:?}"
        );
        assert_eq!(quick.steps(), steps);
    }
}

#[test]
fn arithmetic_and_floor_division() {
    for op in 10..=19 {
        let bytes = frame(&[
            &[7, 255, 1],
            &[7, 1, 2],
            &[op, 255, 255, 1, 3],
            &[8, 255, 4],
            &[20, 1, 255, 5],
            &[8, 1, 6],
            &[0],
        ]);
        compare(
            &bytes,
            &[&[7, 3], &[-7, 3], &[7, -3], &[-7, -3], &[0, -3], &[3, 3]],
        );
        let mut quick = FastProgram::compile(&Program::decode(&bytes).unwrap()).unwrap();
        let bad = match op {
            10 => [i64::MAX, 1],
            11 => [i64::MIN, 1],
            12 => [i64::MAX, 2],
            13 | 14 => {
                assert!(quick.run(&[1, 0], 100).is_none());
                [i64::MIN, -1]
            }
            _ => continue,
        };
        assert!(quick.run(&bad, 100).is_none());
        assert!(quick.run(&[1], 100).is_none());
        assert!(quick.run(&[1, 2], 100).is_some());
    }
}

#[test]
fn loops_count_all_nodes_and_preserve_aliases() {
    // A one-op loop ending at i64::MAX may increment up to that value, never past it.
    let one = frame(&[
        &[7, 0, 1],
        &[7, 1, 2],
        &[5, 2, 5, 3], // const r2 -3
        &[6, 4, 2, 4],
        &[16, 3, 0, 1, 5],
        &[4, 3, 6, 7],
        &[1, 0, 3],
        &[8, 4, 8],
        &[8, 0, 9],
        &[0],
    ]);
    compare(
        &one,
        &[&[i64::MAX - 1, i64::MAX], &[i64::MIN, i64::MIN + 2]],
    );
    let mut quick = FastProgram::compile(&Program::decode(&one).unwrap()).unwrap();
    assert!(quick.run(&[i64::MIN, i64::MAX], u64::MAX).is_none());

    // Enter on an arithmetic node, including when index > bound. The first
    // pass must still run. Register 3 is both temporary and loop predicate.
    let squares = frame(&[
        &[7, 0, 1],
        &[7, 1, 2],
        &[12, 3, 0, 0, 3],
        &[10, 2, 2, 3, 4],
        &[16, 3, 0, 1, 5],
        &[4, 3, 6, 7],
        &[1, 0, 2],
        &[8, 2, 8],
        &[8, 0, 9],
        &[8, 3, 10],
        &[0],
    ]);
    compare(&squares, &[&[-5, 2], &[1, 5], &[2, 2], &[4, -2]]);
    let mut quick = FastProgram::compile(&Program::decode(&squares).unwrap()).unwrap();
    assert!(quick.run(&[3_037_000_499, 3_037_000_500], 20).is_none());
    assert_eq!(quick.run(&[1, 2], 100), Some([5, 2, 0].as_slice()));

    // The first jump enters the middle of the body. On later passes the
    // predicate value left by LT is an operand for the first instruction.
    let interior = frame(&[
        &[7, 1, 1],
        &[3, 3],
        &[11, 4, 4, 3, 3],
        &[6, 2, 4, 4],
        &[10, 4, 4, 0, 5],
        &[16, 3, 0, 1, 6],
        &[4, 3, 7, 8],
        &[1, 0, 2],
        &[8, 2, 9],
        &[8, 4, 10],
        &[0],
    ]);
    compare(&interior, &[&[1], &[6], &[0], &[-2]]);

    // Changing the bound in the body invalidates the induction-count proof.
    let changing = frame(&[
        &[7, 1, 1],
        &[11, 1, 1, 0, 2],
        &[16, 2, 0, 1, 3],
        &[4, 2, 4, 5],
        &[1, 0, 1],
        &[8, 0, 6],
        &[8, 1, 7],
        &[0],
    ]);
    compare(&changing, &[&[10], &[0], &[-2]]);
}

#[test]
fn output_budget_counts_decimal_digits_and_signs() {
    let bytes = frame(&[&[7, 0, 1], &[7, 1, 2], &[2, 0, 4, 3], &[8, 1, 2], &[0]]);
    let mut quick = FastProgram::compile(&Program::decode(&bytes).unwrap()).unwrap();
    let n = (Limits::default().output / 21) as i64;
    assert_eq!(
        quick.run(&[n, i64::MIN], 200_000).unwrap().len(),
        n as usize
    );
    assert!(quick.run(&[n + 1, i64::MIN], 200_000).is_none());
    assert!(quick.run(&[-1, 0], 20).is_none());
    assert_eq!(
        quick.run(&[n + 1, 0], 200_000).unwrap().len(),
        n as usize + 1
    );
}

#[test]
fn graph_eligibility_and_register_reset() {
    for bytes in [
        &include_bytes!("../examples/12_tree.nsb")[..],
        &include_bytes!("../examples/18_builder.nsb")[..],
        &frame(&[&[9, 0, 1], &[0]]),
        // ZigZag LEB128 representation of 2^63.
        &frame(&[
            &[5, 0, 128, 128, 128, 128, 128, 128, 128, 128, 128, 2, 1],
            &[0],
        ]),
    ] {
        assert!(FastProgram::compile(&Program::decode(bytes).unwrap()).is_none());
    }
    compare(include_bytes!("../examples/tape.nsb"), &[&[], &[]]);
    compare(&frame(&[&[1, 255, 1], &[8, 255, 2], &[0]]), &[&[], &[]]);
}

fn run_cli(bytes: &[u8], args: &[&str], slow: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nsrun"));
    cmd.arg("-").args(args);
    if slow {
        cmd.arg("--slow");
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn cli_fallback_preserves_output_errors_and_stats() {
    let bytes = frame(&[&[7, 0, 1], &[8, 0, 2], &[1, 0, 3], &[8, 0, 4], &[0]]);
    let cases: &[&[&str]] = &[
        &["--input", "9223372036854775807", "--stats"],
        &["--input", "9223372036854775808", "--stats"],
        &["--input", "7", "--stats"],
        &["--input", "7", "--trace"],
        &["--input", "7", "--steps", "4"],
        &["--input", "7", "--bits", "3"],
        &["--input", "7", "--output", "2"],
        &[],
    ];
    for &args in cases {
        let fast = run_cli(&bytes, args, false);
        let slow = run_cli(&bytes, args, true);
        assert_eq!(fast, slow, "{args:?}");
        if args == cases[0] {
            assert!(fast.status.success());
            assert_eq!(fast.stdout, b"9223372036854775807\n9223372036854775808\n");
        }
    }
}
