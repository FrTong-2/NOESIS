//! Compare fresh vs reset NVM instances without a process or FFI boundary.
use noesis_nvm::{Limits, Machine, Program, Rights};
use num_bigint::BigInt;
use num_traits::ToPrimitive;
use std::hint::black_box;
use std::time::Instant;
const CALLS: usize = 21_000;
fn fresh(p: &Program, n: usize) -> Machine {
    Machine::new(
        p.clone(),
        vec![BigInt::from(n)],
        Limits::default(),
        Rights::default(),
    )
    .unwrap()
}
fn batch(p: &Program, truth: &[u32], reuse: bool) -> u128 {
    let mut vm = fresh(p, 0);
    let start = Instant::now();
    let mut sum = 0u64;
    for i in 0..CALLS {
        let n = black_box(i % 21);
        if reuse {
            vm.restart(vec![BigInt::from(n)]).unwrap();
        } else {
            vm = fresh(p, n);
        }
        assert!(vm.resume(1024).unwrap());
        let val = vm.register(1).to_u32().unwrap();
        assert_eq!(val, truth[n]);
        sum += val as u64;
    }
    black_box(sum);
    start.elapsed().as_nanos() / CALLS as u128
}
fn main() {
    let tasks = [
        ("affine", (0..21).map(|n| 7 * n + 3).collect::<Vec<u32>>()),
        ("series", (0..21).map(|n| n * (n + 1) / 2 + 3).collect()),
        (
            "fib",
            vec![
                3, 4, 4, 5, 6, 8, 11, 16, 24, 37, 58, 92, 147, 236, 380, 613, 990, 1600, 2587,
                4184, 6768,
            ],
        ),
    ];
    for (name, truth) in tasks {
        let bytes = std::fs::read(format!("benchmarks/corpus/{name}.nsb")).unwrap();
        let g = Program::decode(&bytes).unwrap();
        let mut samples = [vec![], vec![]];
        for round in 0..8 {
            for i in [round % 2, 1 - round % 2] {
                let ns = batch(&g, &truth, i == 1);
                if round > 0 {
                    samples[i].push(ns);
                }
            }
        }
        println!(
            "{{\"name\":\"{name}\",\"calls\":{CALLS},\"fresh_ns\":{:?},\"restart_ns\":{:?}}}",
            samples[0], samples[1]
        );
    }
}
