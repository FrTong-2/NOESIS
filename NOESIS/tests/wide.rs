use noesis_nvm::{wide::WideProgram, Limits, Machine, Program, Rights};
use num_bigint::BigInt;

fn check(program: Program, cases: impl IntoIterator<Item = Vec<BigInt>>) {
    let mut wide = WideProgram::compile(&program).unwrap();
    for args in cases {
        let mut m = Machine::new(
            program.clone(),
            args.clone(),
            Limits::default(),
            Rights::default(),
        )
        .unwrap();
        match m.resume(1_000_000) {
            Ok(true) => {
                let n = m.stats().steps;
                assert!(wide.run(&args, n - 1).is_none());
                assert_eq!(wide.steps(), 0);
                assert_eq!(wide.run(&args, n), Some(m.output()), "{args:?}");
                assert_eq!(wide.steps(), n);
            }
            _ => {
                assert!(wide.run(&args, 1_000_000).is_none(), "{args:?}");
                assert_eq!(wide.steps(), 0);
            }
        }
    }
}

#[test]
fn signs_aliases_and_limits() {
    let max = (BigInt::from(1) << 4096usize) - 1u32;
    let a = (BigInt::from(1) << 394usize) + 17u32;
    for op in [
        "add", "sub", "mul", "div", "mod", "eq", "lt", "and", "or", "xor",
    ] {
        let src = format!(
            "@ 45
            45 input 255 9
            9 input 2 3
            3 out 255 4
            4 {op} 2 255 2 5
            5 out 2 6
            6 not 2 2 7
            7 out 2 8
            8 halt"
        );
        check(
            Program::assemble(&src).unwrap(),
            [
                vec![a.clone(), (-3).into()],
                vec![-&a, 5.into()],
                vec![-&a, -&a],
                vec![max.clone(), 1.into()],
                vec![max.clone(), (-1).into()],
                vec![0.into(), 0.into()],
                vec![a.clone(), a.clone()],
                vec![],
            ],
        );
    }
    let mut wide = WideProgram::compile(
        &Program::assemble(&format!("@ 0\n0 const 2 {max} 1\n1 out 2 2\n2 halt")).unwrap(),
    )
    .unwrap();
    assert_eq!(wide.run(&[], 3).unwrap(), format!("{max}\n").as_bytes());
    assert!(wide.run(&[max + 1u8], 3).is_none()); // even unused inputs are checked
}

#[test]
fn transitions_and_loop_fuel() {
    let fib = Program::decode(include_bytes!("../readable/fibonacci.nsb")).unwrap();
    check(
        fib,
        [-5, 0, 1, 90, 175, 184, 185, 250, 4000, 6000, 100].map(|n| vec![n.into()]),
    );
    // Predicate is read before it is overwritten. The second ADD may cross
    // i128::MAX mid-iteration. INC can cross that boundary independently.
    let program = Program::assemble(
        "@ 0
        0 input 0 1
        1 input 1 2
        2 input 2 3
        3 sub 5 5 4 4
        4 add 2 2 0 5
        5 lt 4 0 1 6
        6 br 4 7 8
        7 inc 0 3
        8 out 2 9
        9 out 5 10
        10 out 4 11
        11 out 0 12
        12 halt",
    )
    .unwrap();
    let a = BigInt::from(i128::MAX);
    check(
        program,
        [
            vec![2.into(), 6.into(), &a - 4u8],
            vec![a.clone(), &a + 2u8, -&a],
            vec![5.into(), 2.into(), a.clone()],
            vec![-&a, 0.into(), 0.into()],
            vec![0.into(), 9.into(), 0.into()],
        ],
    );
}

#[test]
fn decline_preserves_no_partial_state() {
    for bytes in [
        &include_bytes!("../examples/12_tree.nsb")[..],
        &include_bytes!("../examples/18_builder.nsb")[..],
    ] {
        assert!(WideProgram::compile(&Program::decode(bytes).unwrap()).is_none());
    }
    let p = Program::assemble(
        "@ 0
        0 input 0 1
        1 input 1 2
        2 dec 0 4 3
        3 out 1 2
        4 inc 1 5
        5 out 1 6
        6 halt",
    )
    .unwrap();
    let max = (BigInt::from(1) << 4096usize) - 1u32;
    let v = BigInt::from(10).pow(1022);
    check(
        p,
        [
            vec![(-1).into(), 0.into()],
            vec![1.into(), max],
            vec![1024.into(), v.clone()],
            vec![1023.into(), v],
            vec![1.into(), 1.into()],
        ],
    );
}

#[test]
fn loop_aliases_and_interior_entry() {
    // Exercise register reuse with different source/destination overlaps,
    // including the loop predicate. Check all live registers after exit.
    let a = (BigInt::from(1) << 150usize) + 19u32;
    for d in 2..=4 {
        for x in 2..=4 {
            for y in 2..=4 {
                for op in ["add", "sub", "mul"] {
                    let src = format!(
                        "@ 0
                        0 input 1 1
                        1 input 2 2
                        2 input 3 3
                        3 jump 5
                        4 {op} {d} {x} {y} 5
                        5 mov 2 3 6
                        6 add 3 4 2 7
                        7 lt 4 0 1 8
                        8 br 4 9 10
                        9 inc 0 4
                        10 out 0 11
                        11 out 1 12
                        12 out 2 13
                        13 out 3 14
                        14 out 4 15
                        15 halt"
                    );
                    check(
                        Program::assemble(&src).unwrap(),
                        [
                            vec![4.into(), 1.into(), -&a],
                            vec![9.into(), 0.into(), i128::MAX.into()],
                            vec![7.into(), 0.into(), (-4).into()],
                        ],
                    );
                }
            }
        }
    }
}

#[test]
fn changing_bound_and_unrepresentable_cost() {
    let src = "@ 0
        0 input 0 1
        1 input 1 2
        2 sub 1 1 0 3
        3 lt 4 0 1 4
        4 br 4 5 6
        5 inc 0 2
        6 out 1 7
        7 halt";
    check(
        Program::assemble(src).unwrap(),
        [vec![0.into(), 10.into()], vec![5.into(), 80.into()]],
    );
    let p = Program::assemble(&src.replace("sub 1", "sub 2")).unwrap();
    let mut wide = WideProgram::compile(&p).unwrap();
    assert!(wide.run(&[0.into(), u64::MAX.into()], u64::MAX).is_none());
    assert_eq!(wide.steps(), 0);
}
