//! Forward differentiation must produce ordinary checked NSB in both modes.
use noesis_nvm::compiler::{compile, compile_with};
use noesis_nvm::{FastProgram, Limits, Machine, Program, Rights};
use num_bigint::BigInt;

fn check(src: &str, cases: &[(&[i64], &[i64])]) {
    for optimize in [false, true] {
        let unit = compile_with(src.as_bytes(), optimize).unwrap();
        let p = Program::decode(&unit.program.encode().unwrap()).unwrap();
        let mut fast = FastProgram::compile(&p).unwrap();
        for &(args, expected) in cases {
            assert_eq!(fast.run(args, 10000), Some(expected), "{src} {args:?}");
            let mut vm = Machine::new(
                p.clone(),
                args.iter().copied().map(BigInt::from).collect(),
                Limits::default(),
                Rights::default(),
            )
            .unwrap();
            assert_eq!(vm.resume(10000), Ok(true));
            let text = expected
                .iter()
                .map(|n| format!("{n}\n"))
                .collect::<String>();
            assert_eq!(vm.output(), text.as_bytes(), "{src} {args:?}");
        }
    }
}

#[test]
fn signed_polynomial_returns_named_fields_and_consumes_input_once() {
    let src = "f(x) = -(x**3) + 2*x*x - (+x) + 5
d = diff(f, input())
out d
out d.slope + d.value
out input()";
    let unit = compile(src.as_bytes()).unwrap();
    assert_eq!(unit.outputs, ["{value: int, slope: int}", "int", "int"]);
    check(
        src,
        &[
            (&[-3, 42], &[53, -40, 13, 42]),
            (&[0, 42], &[5, -1, 4, 42]),
            (&[2, 42], &[3, -5, -2, 42]),
        ],
    );
}

#[test]
fn composed_helpers_carry_parameter_slopes_and_capture_constant_globals() {
    let src = "a = input()
multiply(x, y) = x*y + a
g(t) = t*t
f(a) = multiply(g(a), a+1)
out diff(f, a)
out diff(f, input())";
    // f(t) = t^3 + t^2 + a. The global 'a' stays constant even if
    // the evaluation point uses the exact same register.
    check(src, &[(&[3, -2], &[39, 33, -1, 8])]);
}

#[test]
fn powers_cover_zero_one_and_the_maximum_in_logarithmic_space() {
    let src = "constant(t) = t**0
identity(t) = t**1
high(t) = t**4096
out diff(constant, input())
out diff(identity, 0)
out diff(high, -1)
out input()";
    assert!(compile_with(src.as_bytes(), false).unwrap().program.len() < 100);
    check(src, &[(&[0, 99], &[1, 0, 0, 1, 1, -4096, 99])]);
}

#[test]
fn horner_supports_global_and_variable_coefficients_and_lexical_shadowing() {
    let src = "c = [input(), 0, -3, 1]
p(x) = poly(c, x)
q(x) = poly([x, x+1], x*x)
z(x) = poly([], x)
poly(x) = x*x + 1
custom(x) = poly(x)
out diff(p, -2)
out diff(q, -2)
out diff(z, 3)
out diff(custom, 7)";
    check(src, &[(&[2], &[-9, 21, -9, 13, 0, 0, 50, 14])]);
}

#[test]
fn checked_arithmetic_keeps_large_values_and_maps_runtime_errors_to_the_body() {
    let src = "square(t) = t*t\nf(x) = square(x)\nout diff(f, input())";
    for optimize in [false, true] {
        let unit = compile_with(src.as_bytes(), optimize).unwrap();
        let mut fast = FastProgram::compile(&unit.program).unwrap();
        assert!(fast.run(&[i64::MAX], 100).is_none());
        let x = BigInt::from(1) << 256usize;
        let mut vm = Machine::new(
            unit.program,
            vec![x.clone()],
            Limits::default(),
            Rights::default(),
        )
        .unwrap();
        assert_eq!(vm.resume(100), Ok(true));
        assert_eq!(vm.output(), format!("{}\n{}\n", &x * &x, 2 * &x).as_bytes());
        vm.restart(vec![BigInt::from(1) << 2048usize]).unwrap();
        assert_eq!(vm.resume(100), Err("bits"));
        let origin = &unit.origins[vm.pc() as usize];
        assert_eq!(origin.loc.line, 1);
        assert_eq!(origin.calls, [3, 2]);
        assert!(vm.output().is_empty());
    }
}

#[test]
fn slope_overflow_is_checked_even_when_the_function_value_is_zero() {
    let src = b"scale = input()\nf(x) = 2*x*scale\nout diff(f, 0)";
    for optimize in [false, true] {
        let unit = compile_with(src, optimize).unwrap();
        let mut vm = Machine::new(
            unit.program,
            vec![BigInt::from(1) << 4095usize],
            Limits::default(),
            Rights::default(),
        )
        .unwrap();
        assert_eq!(vm.resume(100), Err("bits"));
        let origin = &unit.origins[vm.pc() as usize];
        assert_eq!(origin.loc.line, 2);
        assert_eq!(origin.calls, [3]);
        assert!(vm.output().is_empty());
    }
}

#[test]
fn rejects_non_polynomial_bodies_and_reports_the_call_chain() {
    for body in [
        "x // 2",
        "x % 2",
        "abs(x)",
        "input()",
        "x if x else 0",
        "x > 1",
        "[x]",
        "{a:x}",
        "poly([input()], x)",
        "input()**0",
    ] {
        let src = format!("g(t) = t\nh(x) = {body}\nf(x) = g(h(x))\nout diff(f, 3)");
        let msg = compile(src.as_bytes()).expect_err(&src);
        assert!(
            msg.starts_with("2:")
                && msg.contains("diff")
                && msg.contains("called at 3:")
                && msg.contains("called at 4:"),
            "{src} => {msg}"
        );
    }
    for src in [
        "f(x) = x\nout diff(f, [2])",
        "f(x,y) = x+y\nout diff(f, 2)",
        "out diff(missing, 2)",
        "c = [3]\nf(x) = c*x\nout diff(f, 2)",
        "c = [3]\nf(c) = poly(c, c)\nout diff(f, 2)",
        "f(x) = x**x\nout diff(f, 2)",
        "f(x) = x**4097\nout diff(f, 2)",
    ] {
        let msg = compile(src.as_bytes()).expect_err(src);
        assert!(!msg.contains("worker failed"), "{src}");
    }
}

#[test]
fn respects_the_existing_function_expansion_limit() {
    let mut src = String::from("p0(x) = x\n");
    for n in 1..=48 {
        src.push_str(&format!("p{n}(x) = p{}(x)\n", n - 1));
    }
    src.push_str("out diff(p48, 0)");
    assert!(compile(src.as_bytes()).unwrap_err().contains("48 calls"));
}
