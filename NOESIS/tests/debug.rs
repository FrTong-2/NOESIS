//! Exercise the shipped debugger CLI, including replay and source line stops.
use std::fs;
use std::process::{Command, Output};

fn session(file: &str, options: &[&str], commands: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nsc"));
    cmd.args(["debug", file]).args(options);
    for item in commands {
        cmd.args(["--command", item]);
    }
    cmd.output().unwrap()
}

fn ok(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn source_line_and_call_stack() {
    for file in ["readable/energy.ns", "readable/energy.nsp"] {
        let output = ok(session(
            file,
            &["--input", "5"],
            &[
                "break line 1",
                "continue",
                "source",
                "next",
                "break line 1",
                "continue",
                "quit",
                "bad",
            ],
        ));
        assert!(output.contains("> 1 平方(x) = x * x"));
        let states: Vec<_> = output.lines().filter(|s| s.starts_with('{')).collect();
        assert!(states[2].contains("\"line\": 1,"));
        assert!(states[2].contains("\"calls\": [4, 2]"));
        assert_eq!(states[2], states[3]);
        assert!(states[4].contains("\"line\": 2,"));
        assert!(states
            .last()
            .unwrap()
            .contains("\"output_hex\": \"35350a\""));
        assert!(states.last().unwrap().contains("\"halted\": true"));
    }
}

#[test]
fn checkpoints_restore_only_the_committed_step() {
    let tmp = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("debug {}.nsr", std::process::id()));
    let save = format!("save {}", tmp.display());
    let restore = format!("restore {}", tmp.display());
    let file = "examples/06_factorial.nsb";
    let output = ok(session(
        file,
        &[],
        &[
            "break 3", "continue", &save, "break 3", "continue", &restore, "continue",
        ],
    ));
    let rows: Vec<_> = output.lines().filter(|s| s.starts_with('{')).collect();
    assert!(rows[2].contains("\"pc\": 3"));
    assert_eq!(rows[2], rows[6]);
    assert_eq!(rows[5], rows[7]);
    assert!(rows[5].contains("\"halted\": true"));
    let original = fs::read_to_string(&tmp).unwrap();
    assert!(original.starts_with("{\"nsb\": \"4e53421a"));
    assert!(original.ends_with("\", \"steps\": 3, \"inputs\": []}"));
    assert!(!session(file, &[], &[&save]).status.success());
    assert_eq!(original, fs::read_to_string(&tmp).unwrap());
    for args in [&["--input", "1"], &["--steps", "2"]] {
        assert!(!session(file, args, &[&restore]).status.success());
    }
    assert!(!session("examples/02_add.nsb", &[], &[&restore])
        .status
        .success());
    fs::write(&tmp, original.replace("\"steps\": 3", "\"steps\": 500")).unwrap();
    assert!(!session(file, &[], &[&restore]).status.success());
    fs::remove_file(tmp).unwrap();
}

#[test]
fn script_errors_have_diagnostics() {
    let input = session("readable/energy.ns", &[], &["continue"]);
    assert!(!input.status.success());
    let message = String::from_utf8(input.stderr).unwrap();
    assert!(
        message.contains("4:") && message.contains("node 0: input"),
        "{message}"
    );
    for cmd in ["step -1", "break line 999", "bogus"] {
        let result = session("readable/energy.ns", &[], &[cmd]);
        assert!(!result.status.success());
        assert!(!result.stderr.is_empty());
    }
    assert!(!session("readable/energy.nsb", &[], &["source"])
        .status
        .success());
}

#[test]
fn debugger_shows_staged_then_published_nodes() {
    let output = ok(session(
        "examples/18_builder.nsb",
        &["--allow-build"],
        &["step 38", "continue", "list"],
    ));
    let states: Vec<_> = output.lines().filter(|s| s.starts_with('{')).collect();
    assert!(states[1].contains("\"pending\": {\"100\": ["));
    assert!(states[2].contains("\"pending\": {}"));
    assert!(states[2].contains("\"output_hex\": \"34320a\""));
    assert!(output.contains("102 halt"));
}
