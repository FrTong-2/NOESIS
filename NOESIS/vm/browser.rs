//! Browser ABI. One source + decimal arguments per request, no host calls.
//! JS writes only to the allocated request region between synchronous calls.
use crate::{compiler, decimal, Limits, Machine, Rights};
use std::cell::RefCell;

thread_local! {
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn ns_alloc(size: usize) -> *mut u8 {
    BUFFER.with(|cell| {
        let mut data = cell.borrow_mut();
        data.resize(size.min(131072), 0);
        data.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn ns_data() -> *const u8 {
    BUFFER.with(|cell| cell.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn ns_run(split: usize, optimize: bool) -> usize {
    BUFFER.with(|cell| {
        let mut data = cell.borrow_mut();
        let response = execute(&data, split, optimize).unwrap_or_else(|e| format!("error\n{e}"));
        *data = response.into_bytes();
        data.len()
    })
}

fn execute(data: &[u8], split: usize, optimize: bool) -> Result<String, String> {
    if split > data.len() {
        return Err("invalid request".into());
    }
    let (source, raw) = data.split_at(split);
    let c = compiler::compile_with(source, optimize)?;
    let mut inputs = Vec::new();
    for item in std::str::from_utf8(raw)
        .map_err(|_| "invalid input")?
        .split_whitespace()
    {
        inputs.push(decimal::parse(item).ok_or("expected decimal integers separated by spaces")?);
    }
    let code = if c.program.len() <= 500 {
        c.program.dump()
    } else {
        "Graph exceeds 500 nodes.".into()
    };
    let mut vm = Machine::new(c.program, inputs, Limits::default(), Rights::default())?;
    while !vm.halted() {
        let loc = c.origins[vm.pc() as usize].loc;
        vm.step().map_err(|e| {
            loc.err(match e {
                "input" => "missing input() value",
                "steps" => "step limit reached (1,000,000)",
                "bits" => "integer exceeds 4096 bits",
                other => other,
            })
        })?;
    }
    // Output is integer text. The NUL delimiter cannot occur in it.
    Ok(format!(
        "{} {} {} {} {}\n{}\0{}",
        vm.stats().steps,
        vm.node_count(),
        c.closed_sums,
        c.hoisted,
        c.shared,
        String::from_utf8_lossy(vm.output()),
        code
    ))
}
