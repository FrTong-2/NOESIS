use noesis_nvm::{
    compiler::{compile, compile_with},
    wide::WideProgram,
    Limits, Machine, Program, Rights,
};
use num_bigint::BigInt;

fn run(p: &Program, inputs: Vec<BigInt>, bits: u64) -> Result<(Vec<u8>, u64), &'static str> {
    let mut vm = Machine::new(
        p.clone(),
        inputs,
        Limits {
            bits,
            ..Limits::default()
        },
        Rights::default(),
    )?;
    assert!(vm.resume(1_000_000)?);
    Ok((vm.output().to_vec(), vm.stats().steps))
}

#[test]
fn compare_plain_at_every_small_bit_limit() {
    for expr in [
        "sum(1..n)",
        "sum(3 for i in 1..n)",
        "sum(i*i for i in 1..n)",
        "sum(i**3 for i in 1..n)",
        "sum((i+2)**3+3*i*i+7 for i in 1..n)",
        "sum(f(i) for i in 1..n)",
    ] {
        let src = format!("f(x)=x*(x+1)*(x+2)\nn=input()\nout {expr}");
        let opt = compile(src.as_bytes()).unwrap();
        assert_eq!(opt.closed_sums, 1);
        let plain = compile_with(src.as_bytes(), false).unwrap();
        assert_eq!(plain.closed_sums, 0);
        for n in -3..=36 {
            for bits in 1..=22 {
                let value = |p: &Program| run(p, vec![n.into()], bits).map(|v| v.0);
                assert_eq!(
                    value(&opt.program),
                    value(&plain.program),
                    "{expr} {bits} {n}"
                );
            }
        }
    }
}

#[test]
fn cancel_before_multiply_at_full_width() {
    for (power, shift) in [(1, 2048usize), (2, 1365), (3, 1024)] {
        let src = format!("out sum(i**{power} for i in 1..input())");
        let opt = compile(src.as_bytes()).unwrap();
        let n = BigInt::from(1) << shift;
        let t = &n * (&n + 1u8) / 2u8;
        let expected = match power {
            1 => t,
            2 => t * (&n * 2u8 + 1u8) / 3u8,
            _ => &t * &t,
        };
        let (value, steps) = run(&opt.program, vec![n.clone()], 4096).unwrap();
        assert_eq!(value, format!("{expected}\n").as_bytes());
        let mut wide = WideProgram::compile(&opt.program).unwrap();
        assert_eq!(wide.run(&[n.clone()], steps), Some(value.as_slice()));
        assert_eq!(run(&opt.program, vec![2.into()], 4096).unwrap().1, steps);
        assert_eq!(run(&opt.program, vec![n << 1usize], 4096), Err("bits"));
    }
}

#[test]
fn conservative_recognition_and_runtime_faults() {
    for term in [
        "0*(i**3)",
        "i-i",
        "i//2",
        "i%3",
        "i**4",
        "i**0",
        "i if i else 1",
        "input()",
        "x*i",
        "i*18446744073709551615+2*i",
    ] {
        let src = format!("x=input()\nout sum({term} for i in 1..input())");
        assert_eq!(compile(src.as_bytes()).unwrap().closed_sums, 0, "{term}");
    }
    for src in [
        "out sum(0..input())",
        "out sum(i for i in 1..input() if i%2)",
        "out sum(-1..5)",
        "out product(1..5)",
        "f(i)=input()+i\nout sum(f(i) for i in 1..input())",
    ] {
        assert_eq!(compile(src.as_bytes()).unwrap().closed_sums, 0);
    }
    let p = compile(b"out sum(0*(i**3) for i in 1..4)").unwrap().program;
    assert_eq!(run(&p, vec![], 5), Err("bits"));
}

#[test]
fn nested_sums_shadowing_and_input_order() {
    let src = b"i=99\nn=input()\nout sum(sum(i*i for i in 1..j) for j in 1..n)\nout i\nout input()";
    let c = compile(src).unwrap();
    assert_eq!(c.closed_sums, 1);
    let values = run(&c.program, vec![5.into(), 77.into()], 4096).unwrap();
    assert_eq!(values.0, b"105\n99\n77\n");
    let src = b"out sum(i*i for i in input()..input())\nout input()";
    assert_eq!(compile(src).unwrap().closed_sums, 0);
}
