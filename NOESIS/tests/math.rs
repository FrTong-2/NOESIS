//! Compare optimized and plain graphs with explicit answers and the exact interpreter.
use noesis_nvm::compiler::{compile, compile_with};
use noesis_nvm::{formats, toolchain::Unit, wide::WideProgram, Limits, Machine, Program, Rights};
use num_bigint::BigInt;
use std::fs;

fn execute(g: &Program, input: &[i64], expected: &str) -> u64 {
    let inputs: Vec<BigInt> = input.iter().copied().map(Into::into).collect();
    let mut m = Machine::new(
        g.clone(),
        inputs.clone(),
        Limits::default(),
        Rights::default(),
    )
    .unwrap();
    assert_eq!(m.resume(1_000_000), Ok(true));
    assert_eq!(std::str::from_utf8(m.output()).unwrap(), expected);
    let steps = m.stats().steps;
    let mut wide = WideProgram::compile(g).unwrap();
    assert_eq!(wide.run(&inputs, steps - 1), None);
    assert_eq!(wide.run(&inputs, steps), Some(expected.as_bytes()));
    assert_eq!(wide.steps(), steps);
    steps
}
fn both(src: &str, input: &[i64], expected: &str) {
    for opt in [false, true] {
        let c = compile_with(src.as_bytes(), opt).unwrap();
        assert_eq!(c.origins.len(), c.program.len());
        execute(&c.program, input, expected);
    }
}

#[test]
fn powers_precedence_input_order_and_complexity() {
    both(
        "out -2**2\nout (-2)**2\nout 2*3**2\nout 0**0\nout input()**0\nout input()\nout [2,-3]**3",
        &[9, 11],
        "-4\n4\n18\n1\n1\n11\n8\n-27\n",
    );
    let c = compile(b"out input()**4095").unwrap();
    assert!(
        c.program.len() < 30,
        "a power should require logarithmically many nodes"
    );
    let answer = BigInt::from(-2).pow(4095);
    execute(&c.program, &[-2], &format!("{answer}\n"));
    let p = compile(b"out input()**4096").unwrap().program;
    let mut m = Machine::new(p, vec![2.into()], Limits::default(), Rights::default()).unwrap();
    assert_eq!(m.resume(1000), Err("bits"));
}
#[test]
fn vector_tensor_and_polynomial_rules() {
    both("out sumsq([-1,2,-3])\nout sumsq([])\nout trace([[2,5],[3,-2]])\nout outer([2,-3],[4,5])\nout poly([2,0,-3,1],3)\nout poly([],7)\nout poly([42],input())\nout input()",
        &[7,9],"14\n0\n0\n8\n10\n-12\n-15\n46\n0\n42\n9\n");
    both(
        "v = [input(),input()]\nout outer(v,v) |> trace\nout sumsq(v)",
        &[6, 8],
        "100\n100\n",
    );
}
#[test]
fn powers_of_matrices_keep_algebra_and_shape() {
    both("a=[[1,2],[3,4]]\nout a**2\nout matpow(a,2)\nout matpow(a,0)\nout matpow(a,1)\nout matpow(a,3)",
        &[],"1\n4\n9\n16\n7\n10\n15\n22\n1\n0\n0\n1\n1\n2\n3\n4\n37\n54\n81\n118\n");
    let (mut a, mut b) = (BigInt::from(0), BigInt::from(1));
    for _ in 0..512 {
        (a, b) = (b.clone(), a + b)
    }
    both(
        "out matpow([[1,1],[1,0]],512) @ [1,0]",
        &[],
        &format!("{b}\n{a}\n"),
    );
}
#[test]
fn minors_handle_singular_matrices_and_sign() {
    both(
        "out det([[8]])\nout det([[0,1],[2,3]])\nout det([[1,2,3],[4,5,6],[7,8,9]])",
        &[],
        "8\n-2\n0\n",
    );
    let src =
        "out det([[input(),input(),input()],[input(),input(),input()],[input(),input(),input()]])";
    let c = compile(src.as_bytes()).unwrap();
    for seed in 0..67 {
        let [a, b, c0, d, e, f, g, h, i] =
            std::array::from_fn(|k| (seed * (k as i64 + 1) + k as i64 * k as i64) % 17 - 8);
        let expected = a * e * i + b * f * g + c0 * d * h - c0 * e * g - b * d * i - a * f * h;
        execute(
            &c.program,
            &[a, b, c0, d, e, f, g, h, i],
            &format!("{expected}\n"),
        );
    }
    let rows = (0..8)
        .map(|i| {
            let cols = (0..8)
                .map(|j| {
                    if i > j {
                        "0".into()
                    } else {
                        (i + j + 1).to_string()
                    }
                })
                .collect::<Vec<String>>();
            format!("[{}]", cols.join(","))
        })
        .collect::<Vec<_>>();
    let det = (1..=15).step_by(2).product::<usize>();
    let c = compile(format!("out det([{}])", rows.join(",")).as_bytes()).unwrap();
    execute(&c.program, &[], &format!("{det}\n"));
}
#[test]
fn invalid_shapes_exponents_and_scopes() {
    for src in [
        "out det([[1,2]])",
        "out det(2)",
        "out trace([1])",
        "out matpow([[1],[2]],0)",
        "out matpow([[2]],-1)",
        "out 1**4097",
        "out 2**input()",
        "out 2**3**4",
        "out 2**-1",
        "out poly([[2,3]],1)",
        "out poly([2],[3])",
        "out outer(1,[2])",
        "out sumsq(1..4)",
    ] {
        assert!(compile(src.as_bytes()).is_err(), "{src}");
    }
    both("f(x)=trace([[x]])\ntrace(a,b)=a+b\nmatpow(x)=x+2\ndiff(a,b)=a-b\nout f(8)\nout trace(3,4)\nout matpow(6)\nout diff(8,3)",&[],"8\n7\n8\n5\n");
}
#[test]
fn motion_skips_only_pure_invariants_and_preserves_empty_domain() {
    let src = b"x=input()\ny=input()\nn=input()\nout sum((x*y+3)*i for i in 1..n)";
    let opt = compile(src).unwrap();
    let plain = compile_with(src, false).unwrap();
    assert_eq!(opt.hoisted, 3);
    assert_eq!(plain.hoisted, 0);
    let a = execute(&opt.program, &[3, 7, 100], "121200\n");
    let b = execute(&plain.program, &[3, 7, 100], "121200\n");
    assert_eq!(b - a, 3 * 99);
    both(
        "x=input()\nout sum((10//x)*i for i in 1..input())",
        &[0, 0],
        "0\n",
    );
    both(
        "out sum(input()*i for i in 1..3)\nout input()",
        &[2, 3, 5, 42],
        "23\n42\n",
    );
    both("step(s,i)=(s+2)*i\nout fold(step,0,1..4)", &[], "128\n");
    both(
        "x=input()\nout sum(sum((i+x)*j for j in 1..3) for i in 1..5)",
        &[2],
        "150\n",
    );
}
#[test]
fn archived_pre_motion_graph_keeps_its_original_control_flow() {
    let raw = b"x=input()\ny=input()\nout sum((x*y)*i for i in 1..input())";
    let old = compile_with(raw, false).unwrap();
    let current = compile(raw).unwrap();
    assert_ne!(old.program.encode(), current.program.encode());
    let temp = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("target/pre-motion-{}.nsp", std::process::id()));
    fs::write(&temp, formats::pack(raw, &old.program).unwrap()).unwrap();
    let loaded = Unit::load(&temp);
    fs::remove_file(temp).unwrap();
    assert_eq!(loaded.unwrap().program.encode(), old.program.encode());
}
