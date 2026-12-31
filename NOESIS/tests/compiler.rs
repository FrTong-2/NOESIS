//! Source-to-NSB tests. Check arithmetic against independent answers and the
//! previous release's binaries, in addition to comparing both execution paths.
use noesis_nvm::compiler::{compile, compile_with};
use noesis_nvm::{FastProgram, Limits, Machine, Program, Rights};
use num_bigint::BigInt;
use std::fs;

fn machine(p: &Program, args: &[i64]) -> Machine {
    Machine::new(
        p.clone(),
        args.iter().copied().map(BigInt::from).collect(),
        Limits::default(),
        Rights::default(),
    )
    .unwrap()
}

// Each oracle below uses small intermediate values. Failure to take the
// checked-integer route is therefore also a regression for these cases.
fn check(p: &Program, args: &[i64], expected: &[i64]) {
    let mut vm = machine(p, args);
    assert_eq!(vm.resume(1_000_000), Ok(true), "inputs={args:?}");
    let text = expected
        .iter()
        .map(|x| format!("{x}\n"))
        .collect::<String>();
    assert_eq!(vm.output(), text.as_bytes(), "inputs={args:?}");
    let steps = vm.stats().steps;
    let mut fast = FastProgram::compile(p).unwrap();
    assert!(fast.run(args, steps - 1).is_none());
    assert_eq!(fast.run(args, steps), Some(expected), "inputs={args:?}");
    assert_eq!(fast.steps(), steps);
}

fn both(source: &str, test: impl Fn(&Program)) {
    for optimize in [false, true] {
        let unit = compile_with(source.as_bytes(), optimize).unwrap();
        assert_eq!(unit.origins.len(), unit.program.len());
        let nsb = unit.program.encode().unwrap();
        test(&Program::decode(&nsb).unwrap());
    }
}

#[test]
fn previous_archives_preserve_graphs_even_when_source_now_optimizes() {
    let mut checked = 0;
    for entry in fs::read_dir("readable").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "ns") {
            continue;
        }
        let compiled = compile(&fs::read(&path).unwrap()).unwrap();
        if compiled.closed_sums == 0 {
            assert_eq!(
                compiled.program.encode().unwrap(),
                fs::read(path.with_extension("nsb")).unwrap()
            );
        }
        let old = noesis_nvm::toolchain::Unit::load(&path.with_extension("nsp")).unwrap();
        assert_eq!(
            old.program.encode().unwrap(),
            fs::read(path.with_extension("nsb")).unwrap(),
            "{}",
            path.display()
        );
        checked += 1;
    }
    assert!(checked >= 20);
}

#[test]
fn new_examples_have_independent_expected_answers() {
    let fixtures: &[(&str, &[i64], &[i64])] = &[
        ("fib", &[25], &[75025]),
        ("stats", &[5], &[5, 15, 55]),
        ("pipeline", &[8], &[100]),
        ("short_circuit", &[], &[1, 0]),
        ("count", &[30], &[14]),
        ("grade", &[], &[93, 1]),
        ("ledger", &[], &[28, -5]),
        ("model", &[], &[12, -3]),
    ];
    for (name, args, expected) in fixtures {
        let src = fs::read_to_string(format!("showcase/{name}.ns")).unwrap();
        both(&src, |p| check(p, args, expected));
    }
}

#[test]
fn new_reductions_preserve_legacy_user_bindings() {
    let variables = "
count = 13
any = 20
all = 2
out count * all + any";
    both(variables, |p| check(p, &[], &[46]));
    let functions = "
count(x, y) = x - y
any(x) = 2 * x
all(x) = x + 7
out all(any(count(input(), 4)))
out count(x for x in [0, -1, 1])
out any(x for x in [0, -1])
out all(x for x in [4, 0])";
    both(functions, |p| check(p, &[6], &[11, 2, 1, 0]));

    // The built-ins were in scope at definition time. Inlining an existing
    // definition later must not rebind it to an incompatible function.
    let shadow = "
nonzero(xs) = count(xs)
count(a, b) = a + b
any(x) = any([x, 0]) + 3
out nonzero([0, 8, -1])
out count(1, 2)
out any(9)";
    both(shadow, |p| check(p, &[], &[2, 3, 4]));
}

#[test]
fn pipe_preserves_evaluation_order_and_single_evaluation() {
    let piped = "f(x,y) = x*x - y\nout input() |> f(input()) |> abs\nout input()";
    let plain = "f(x,y) = x*x - y\nout abs(f(input(),input()))\nout input()";
    let bytes = |text: &str| compile(text.as_bytes()).unwrap().program.encode().unwrap();
    assert_eq!(bytes(piped), bytes(plain));
    both(piped, |p| check(p, &[3, 12, 7], &[3, 7]));
}

#[test]
fn filtered_bodies_and_boolean_reductions_skip_effects() {
    let source = "
out sum(12 // x for x in -1..1 if x != 0)
out product(input() for x in [3, 5, 1, 8] if x > 4)
out any(input() for x in 1..10000000)
out all(input() for x in [3, 4, 5, 6])
out input()";
    both(source, |p| {
        check(p, &[3, 7, 0, -4, -3, 0, 44], &[0, 21, 1, 0, 44])
    });
    let neutral = "
out sum(input() for i in 3..1)
out product(input() for i in [] )
out count(input() for i in 1..5 if 0)
out any(input() for i in [0] if i)
out all(input() for i in 1..5 if 0)
out all([])
out any(1..0)";
    both(neutral, |p| check(p, &[], &[0, 1, 0, 0, 1, 1, 0]));
}

#[test]
fn branch_local_values_do_not_escape_skipped_paths() {
    let src = "
x = input()
y = input()
out (x*y if x < 0 else 99)
out any((x*y + k) > 0 for k in 1..y)
out x*y
out (0 and input()) or (x or input())
out input()";
    both(src, |p| {
        check(p, &[2, -5, 9], &[99, 0, -10, 1, 9]);
        check(p, &[-1, 5, 8], &[-5, 0, -5, 1, 8]);
        check(p, &[0, 8, -2, 11], &[99, 1, 0, 1, 11]);
    });
}

#[test]
fn record_permutations_update_simultaneously_even_with_aliases() {
    let src = "
step(s, i) = {pair:[s.pair[1],s.tail.a], tail:{a:s.pair[0], b:s.pair[0]}}
seed = {pair:[2,3], tail:{a:5,b:7}}
final = fold(step,seed,1..input())
out final
out final.tail.b";
    both(src, |p| {
        let mut values = [2, 3, 5, 7];
        for n in 0..=9 {
            let [a, b, c, d] = values;
            check(p, &[n], &[a, b, c, d, d]);
            values = [b, c, a, a];
        }
    });

    // A matrix spans several registers. An empty field contributes no width.
    // Both alternatives still have to agree on field layout at the join.
    let branches = "
left = {empty: [], a: [[1,2],[3,4]], b: [5,6]}
right = {empty: [], a: [[5,6],[7,8]], b: [9,10]}
v = left if input() else right
out v.a[1,0]
out transpose(v.a) @ v.b";
    both(branches, |p| {
        check(p, &[1], &[3, 23, 34]);
        check(p, &[0], &[7, 115, 134]);
    });
}

#[test]
fn nested_reductions_shadow_locals_but_not_function_globals() {
    let src = "
i = input()
scale(v) = i * v
total(i) = sum(scale(i) + j for j in 1..i if any(i == j for i in 2..j))
out sum(total(i) for i in 1..input())
out i";
    both(src, |p| {
        for scale in [-4, 0, 5] {
            for n in -1..9 {
                let mut sum = 0;
                for i in 1..=n {
                    for j in 2..=i {
                        sum += scale * i + j;
                    }
                }
                check(p, &[scale, n], &[sum, scale]);
            }
        }
    });
}

#[test]
fn signed_domains_filter_truth_and_nested_control() {
    let src = "
a = input()
b = input()
out count(x for x in a..b if x % 2 == 0)
out any(x < -1 for x in a..b if x % 2)
out all(x >= 0 for x in a..b if x % 2 == 0)
out sum((x*x if x < 0 else x) for x in a..b if x%3)";
    both(src, |p| {
        for a in -5..=5 {
            for b in -5..=5 {
                let even = (a..=b).filter(|x| x % 2 == 0);
                let n = even.clone().filter(|&x| x != 0).count() as i64;
                let any = (a..=b).any(|x| x % 2 != 0 && x < -1);
                let all = even.clone().all(|x| x >= 0);
                let sum = (a..=b)
                    .filter(|x| x % 3 != 0)
                    .map(|x| if x < 0 { x * x } else { x })
                    .sum();
                check(p, &[a, b], &[n, any.into(), all.into(), sum]);
            }
        }
    });
}

#[test]
fn runtime_errors_survive_identity_optimizations_with_call_origins() {
    let raw = "\u{feff}ratio(x) = 9 // x\r\nwrapped(x) = 0 * ratio(x)\r\nout wrapped(input())\r\n";
    for optimize in [true, false] {
        let unit = compile_with(raw.as_bytes(), optimize).unwrap();
        let mut vm = machine(&unit.program, &[0]);
        assert_eq!(vm.resume(50), Err("divide by zero"));
        let origin = &unit.origins[vm.pc() as usize];
        assert_eq!(origin.loc.line, 1);
        assert_eq!(origin.calls, [3, 2]);
        assert!(vm.output().is_empty());
        assert_eq!(machine(&unit.program, &[]).resume(50), Err("input"));
    }
}

#[test]
fn inclusive_endpoints_never_require_a_sentinel_past_the_limit() {
    both("out sum(1 for x in input()..input())", |p| {
        check(p, &[i64::MAX - 1, i64::MAX], &[2]);
        check(p, &[i64::MIN, i64::MIN], &[1]);
        check(p, &[i64::MAX, i64::MIN], &[0]);
    });
}

#[test]
fn large_results_use_exact_arithmetic_and_respect_vm_limits() {
    both("out input() + 1", |p| {
        let mut fast = FastProgram::compile(p).unwrap();
        assert!(fast.run(&[i64::MAX], 100).is_none());
        let mut full = machine(p, &[i64::MAX]);
        assert_eq!(full.resume(100), Ok(true));
        assert_eq!(full.output(), b"9223372036854775808\n");
        let max = (BigInt::from(1) << 4096usize) - 1;
        full.restart(vec![max]).unwrap();
        assert_eq!(full.resume(100), Err("bits"));
        assert!(full.output().is_empty());
    });
}

#[test]
fn register_budget_bounds_liveness_instead_of_source_length() {
    let seq = (0..257)
        .cycle()
        .take(514)
        .map(|n| format!("out {n}\n"))
        .collect::<String>();
    let optimized = compile(seq.as_bytes()).unwrap();
    assert!(optimized.peak_registers <= 256);
    let input = vec!["input()"; 257].join(",");
    let err = compile(format!("out [{input}]").as_bytes()).unwrap_err();
    assert!(err.contains("register pressure"), "{err}");
}

#[test]
fn reject_invalid_source_without_worker_failures() {
    for src in [
        "out {x: 1, x: 2}",
        "out {x: 1}.y",
        "out 1.a",
        "out {x: 1..4}",
        "out {x: 1} if input() else {y: 1}",
        "out [1, 2] @ [3]",
        "out [[1, 2], [3]]",
        "out [[1]][0,1]",
        "out count([1] for k in 1..2)",
        "out sum(x for x in 1..2 if [x])",
        "out any(x for x in [] if missing)",
        "out all(x for x in 1..2)\nout x",
        "step(s,i) = {b:s.a, a:s.b}\nout fold(step, {a:1, b:2}, 1..2)",
        "out fold(missing, 0, [])",
        "out sum(1..4) |> unknown",
        "f(x) = x\nout 1 |> f(2)",
        "f(x) = f(x)\nout 1",
        "f(x) = z\nz = 7\nout 0",
        "x = 1\nx = 2\nout x",
        "x = 5",
    ] {
        let msg = compile(src.as_bytes()).expect_err(src);
        assert!(!msg.contains("worker failed"), "{src}");
    }
    assert!(compile(b"out \xff").is_err());
    assert!(compile(&vec![b'#'; (1 << 20) + 1]).is_err());
}
