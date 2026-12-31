use std::io::Write;
use std::process::{Command, Output, Stdio};

fn add(rows: &str, slow: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nsbatch"));
    command.arg("examples/02_add.nsb").arg("--stats");
    if slow {
        command.arg("--slow");
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(rows.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn mixed_rows_keep_exact_values_and_fall_back_per_row() {
    let zeros = "0".repeat(1233);
    let rows = format!("+{zeros}1 -{zeros}2\r\n9223372036854775807 1\n1{zeros} -1\n3 5");
    let quick = add(&rows, false);
    let full = add(&rows, true);
    assert!(quick.status.success() && full.status.success());
    assert_eq!(quick.stdout, full.stdout);
    assert_eq!(
        quick.stdout,
        format!("-1\n9223372036854775808\n{}\n8\n", "9".repeat(1233)).as_bytes()
    );
    assert_eq!(
        quick.stderr,
        b"{\"rows\":4,\"fast\":2,\"wide\":2,\"full\":0}\n"
    );
    assert_eq!(full.stderr, b"{\"rows\":4,\"fast\":0,\"full\":4}\n");
}

fn reject(token: &str, diagnostic: &str) {
    let rows = format!("2 3\n{token}\n4 5\n");
    let quick = add(&rows, false);
    let full = add(&rows, true);
    assert_eq!(quick, full);
    assert_eq!(quick.status.code(), Some(2));
    assert_eq!(quick.stdout, b"5\n");
    assert_eq!(
        quick.stderr,
        format!("nsbatch: row 2{diagnostic}\n").as_bytes()
    );
}

#[test]
fn count_leading_zeros_and_exclude_the_sign() {
    let zeros = "0".repeat(1234);
    for sign in ["", "+", "-"] {
        reject(
            &format!("0 {sign}{zeros}1"),
            ": invalid decimal input or too many digits",
        );
    }
}

#[test]
fn report_the_first_invalid_row() {
    reject("0 2_0", ": invalid decimal input or too many digits");
    reject(&format!("0 {}", "9".repeat(1234)), ": input or bits");
    reject("42", ", node 1: input");
}
