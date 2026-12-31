use noesis_nvm::{Limits, Machine, Program, Rights};
use num_bigint::BigInt;
fn machine(bytes: &[u8], rights: Rights, limits: Limits) -> Machine {
    Machine::new(Program::decode(bytes).unwrap(), vec![], limits, rights).unwrap()
}
#[test]
fn compiled_tape_uses_two_counters() {
    let mut vm = machine(
        include_bytes!("../examples/tape.nsb"),
        Rights::default(),
        Limits::default(),
    );
    let mut seen = [false; 3];
    while !vm.halted() {
        let op = vm.step().unwrap();
        assert!(op <= 2);
        seen[op as usize] = true;
    }
    assert_eq!(seen, [true; 3]);
    assert_eq!(vm.stats().steps, 171);
    assert_eq!(vm.pc(), 7);
    assert_eq!(*vm.register(0), BigInt::from(1));
    assert_eq!(*vm.register(1), BigInt::from(0));
}
#[test]
fn permissions_and_publication() {
    let b = include_bytes!("../examples/18_builder.nsb");
    let mut vm = machine(b, Rights::default(), Limits::default());
    assert_eq!(vm.resume(200), Err("permission"));
    assert_eq!(vm.pc(), 13);
    assert_eq!(vm.stats().steps, 13);
    assert_eq!(vm.node_count(), 39);
    let mut vm = machine(
        b,
        Rights {
            extend: true,
            ..Default::default()
        },
        Limits::default(),
    );
    assert!(!vm.resume(38).unwrap());
    assert_eq!(vm.node_count(), 39);
    assert_eq!(vm.stats().builds, 3);
    assert_eq!(vm.restart(vec![]), Err("graph was staged"));
    assert_eq!(vm.step().unwrap(), 26);
    assert_eq!(vm.node_count(), 42);
    assert!(vm.resume(3).unwrap());
    assert_eq!(vm.output(), b"42\n");
}
#[test]
fn bounded_fault_is_atomic() {
    let mut vm = machine(
        include_bytes!("../examples/06_factorial.nsb"),
        Rights::default(),
        Limits {
            bits: 4,
            ..Default::default()
        },
    );
    assert_eq!(vm.resume(100), Err("bits"));
    let pc = vm.pc();
    let stats = vm.stats().clone();
    assert_eq!(vm.step(), Err("bits"));
    assert_eq!(*vm.register(1), BigInt::from(10));
    assert_eq!(vm.pc(), pc);
    assert_eq!(vm.stats(), &stats);
}
#[test]
fn static_restart_clears_effects() {
    let mut vm = machine(
        include_bytes!("../examples/12_tree.nsb"),
        Rights::default(),
        Limits::default(),
    );
    assert!(vm.resume(200).unwrap());
    assert_ne!(*vm.register(8), BigInt::ZERO);
    assert_ne!(vm.cell(10), BigInt::ZERO);
    let stats = vm.stats().clone();
    let output = vm.output().to_vec();
    vm.restart(vec![]).unwrap();
    assert_eq!(vm.cell(10), BigInt::ZERO);
    for i in 0..=255 {
        assert_eq!(*vm.register(i), BigInt::ZERO);
    }
    assert!(vm.resume(200).unwrap());
    assert_eq!(vm.stats(), &stats);
    assert_eq!(vm.output(), output);
}
