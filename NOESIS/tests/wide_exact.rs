use noesis_nvm::{wide::WideProgram, Limits, Machine, Program, Rights};
use num_bigint::BigInt;
use std::fmt::Write;

// Registers 0 and 1 are the index and bound, 5 is the branch predicate.
// Emit a prefix before any potential fault and expose all registers on exit.
fn counted(body: &[&str], cases: impl IntoIterator<Item = [BigInt; 6]>) {
    let mut src = String::from("@ 0\n");
    for i in 0..6 {
        writeln!(src, "{i} input {i} {}", i + 1).unwrap();
    }
    src.push_str("6 out 2 7\n");
    for (i, op) in body.iter().enumerate() {
        writeln!(src, "{} {op} {}", i + 7, i + 8).unwrap();
    }
    let t = 7 + body.len();
    writeln!(src, "{t} lt 5 0 1 {}", t + 1).unwrap();
    writeln!(src, "{} br 5 {} {}", t + 1, t + 2, t + 3).unwrap();
    writeln!(src, "{} inc 0 7", t + 2).unwrap();
    for i in 0..8 {
        writeln!(src, "{} out {i} {}", t + 3 + i, t + 4 + i).unwrap();
    }
    writeln!(src, "{} halt", t + 11).unwrap();
    let p = Program::assemble(&src).unwrap();
    let mut wide = WideProgram::compile(&p).unwrap();
    for args in cases {
        let mut m = Machine::new(
            p.clone(),
            args.to_vec(),
            Limits::default(),
            Rights::default(),
        )
        .unwrap();
        match m.resume(1000) {
            Ok(true) => {
                let n = m.stats().steps;
                // Exhaust fuel inside the loop, then rerun with exact fuel.
                assert!(wide.run(&args, n - 10).is_none());
                assert_eq!(wide.steps(), 0);
                assert_eq!(wide.run(&args, n), Some(m.output()), "{src}\n{args:?}");
                assert_eq!(wide.steps(), n);
            }
            Err("divide by zero" | "bits") => {
                assert!(wide.run(&args, 1000).is_none(), "{src}\n{args:?}");
                assert_eq!(wide.steps(), 0);
            }
            other => panic!("{other:?}\n{src}\n{args:?}"),
        }
    }
}

#[test]
fn signed_floor_and_mid_iteration_promotion() {
    let mut cases = Vec::new();
    for x in [i128::MIN, -7, -6, 0, 6, 7, i128::MAX] {
        for y in [i128::MIN, -3, -1, 0, 1, 3, i128::MAX] {
            cases.push([0, 2, x, y, 0, 9].map(BigInt::from));
        }
    }
    // MIN / -1 must resume at DIV without repeating the predicate addition.
    counted(&["add 6 6 5", "div 4 2 3", "add 7 7 4", "mov 2 4"], cases);
    // Division by zero only after two successful iterations.
    counted(
        &["div 2 2 0"],
        [[-2, 1, 17, 0, 0, 0], [1, 3, 17, 0, 0, 0]].map(|a| a.map(BigInt::from)),
    );
}

#[test]
fn signed_binary_scales_and_small_quotients() {
    let mut cases = vec![];
    for shift in [0usize, 1, 31, 32, 63, 64, 129, 700, 2047, 4095] {
        let k = BigInt::from(1) << shift;
        for divisor in [k.clone(), -&k, &k + 3u8, -&k - 3u8] {
            for a in [
                BigInt::ZERO,
                1.into(),
                &k - 1u8,
                k.clone(),
                &k + 1u8,
                (BigInt::from(1) << 2047usize) + 7u8,
            ] {
                for x in [a.clone(), -a] {
                    cases.push([0.into(), 0.into(), x, divisor.clone(), 0.into(), 0.into()]);
                }
            }
        }
    }
    counted(&["div 2 2 3"], cases.clone());
    counted(&["div 3 2 3"], cases.clone());
    counted(&["mul 2 2 3"], cases.clone());
    counted(&["mul 3 3 2"], cases);
}

#[test]
fn scalar_boundaries_and_intermediate_overflow() {
    let limb = BigInt::from(1) << 64usize;
    let word = BigInt::from(1) << 32usize;
    let big = (BigInt::from(1) << 511usize) + 13u8;
    let mut cases = Vec::new();
    for k in [&word - 1u8, word, &limb - 1u8, limb, 0.into(), 3.into()] {
        for x in [big.clone(), -&big] {
            cases.push([0.into(), 2.into(), x, k.clone(), 0.into(), 0.into()]);
        }
    }
    counted(&["mul 2 2 3", "div 2 2 3"], cases.clone());
    counted(&["div 4 2 3", "add 6 4 2"], cases.clone());
    counted(&["mul 4 3 2", "div 3 4 3", "mov 4 3"], cases);
    // Exact cancellation cannot conceal an oversized intermediate result.
    counted(
        &["mul 2 2 3", "div 2 2 3"],
        [4095usize, 4094].map(|bits| {
            [
                0.into(),
                1.into(),
                BigInt::from(1) << bits,
                2.into(),
                0.into(),
                0.into(),
            ]
        }),
    );
}

#[test]
fn seeded_register_reuse() {
    let mut seed = 0x1acb_7309u32;
    let mut pick = |n: u32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) % n
    };
    for _ in 0..256 {
        let mut body = Vec::new();
        for j in 0..8 {
            let op = if j == 3 {
                "div"
            } else {
                ["add", "sub", "mul", "mov"][pick(4) as usize]
            };
            let d = 2 + pick(4);
            let x = 2 + pick(4);
            body.push(if op == "mov" {
                format!("{op} {d} {x}")
            } else {
                format!("{op} {d} {x} {}", pick(6))
            });
        }
        let ops: Vec<_> = body.iter().map(String::as_str).collect();
        counted(
            &ops,
            [
                5.into(),
                i128::MAX.into(),
                (BigInt::from(1) << 192usize) + 1u8,
            ]
            .map(|x| [1.into(), 4.into(), x, (-7).into(), 3.into(), 2.into()]),
        );
    }
}
