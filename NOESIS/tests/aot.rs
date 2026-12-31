//! The linker tests require a matching Rust toolchain and built SDK.
//! Run cargo build --release --locked --lib --bins first, then
//! cargo test --release --locked --test aot -- --ignored.
use noesis_nvm::{aot, compiler::compile, Program};
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture {
    dir: PathBuf,
    src: PathBuf,
    bin: PathBuf,
}
impl Fixture {
    fn new(text: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".tools");
        fs::create_dir_all(&root).unwrap();
        let dir = root.join(format!(
            "AOT example {} {}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let src = dir.join("输入 source.ns");
        let bin = dir.join(format!("demo output{}", env::consts::EXE_SUFFIX));
        fs::write(&src, text).unwrap();
        Self { dir, src, bin }
    }
    fn build(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_nsc"))
            .arg("native")
            .arg(&self.src)
            .arg("-o")
            .arg(&self.bin)
            .output()
            .unwrap()
    }
    fn linked(text: &str) -> Self {
        let test = Self::new(text);
        let out = test.build();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(test.bin.is_file());
        assert_eq!(fs::read_to_string(&test.src).unwrap(), text);
        fs::remove_file(&test.src).unwrap();
        // No adjacent library, bytecode, source or debug file is needed.
        assert_eq!(fs::read_dir(&test.dir).unwrap().count(), 1);
        test
    }
    fn execute(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = Command::new(&self.bin)
            .current_dir(&self.dir)
            .env("PATH", "")
            .env_remove("PYTHONPATH")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.src);
        let _ = fs::remove_file(&self.bin);
        let _ = fs::remove_dir(&self.dir);
    }
}
#[test]
fn refuses_existing_output_even_without_linker() {
    let test = Fixture::new("out 1");
    fs::write(&test.bin, b"keep").unwrap();
    let out = test.build();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists"));
    assert_eq!(fs::read(&test.bin).unwrap(), b"keep");
    #[cfg(windows)]
    assert!(aot::build(
        &compile(b"out 1").unwrap().program,
        &test.dir.join("new.txt")
    )
    .unwrap_err()
    .contains(".exe"));
}
#[test]
fn very_large_graph_does_not_start_linker() {
    let test = Fixture::new("out 1");
    let mut asm = String::from("@ 0\n");
    for i in 0..2049 {
        asm.push_str(&format!("{i} halt\n"));
    }
    let graph = Program::assemble(&asm).unwrap();
    assert!(aot::build(&graph, &test.bin).unwrap_err().contains("2048"));
    assert!(!test.bin.exists());
}
#[test]
#[ignore = "uses local release SDK and rustc"]
fn native_checked_integer_branches_and_fallback() {
    let test=Fixture::linked("a = input()\nb = input()\nout a\nout a // b\nout a % b\nout a * b\nout abs(a) if a < 0 else b");
    let run = test.execute(&["--input", "-11", "--input", "3"], "");
    assert!(run.status.success());
    assert_eq!(run.stdout, b"-11\n-4\n1\n-33\n11\n");
    let run = test.execute(
        &["--batch"],
        "11 -3\n-9223372036854775808 -1\n9223372036854775808 1\n7 2\n",
    );
    assert!(run.status.success());
    assert_eq!(run.stdout,b"11\n-4\n-1\n-33\n-3\n-9223372036854775808\n9223372036854775808\n0\n9223372036854775808\n9223372036854775808\n9223372036854775808\n9223372036854775808\n0\n9223372036854775808\n1\n7\n3\n1\n14\n2\n");
    let run = test.execute(&["--batch"], "1 1\n7 0\n5 2\n");
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run.stderr).contains("row 2: node "));
    assert_eq!(run.stdout, b"1\n1\n0\n1\n1\n");
    let run = test.execute(&["--batch"], &format!("{}1 2\n", "0".repeat(1234)));
    assert_eq!(run.status.code(), Some(2));
    assert!(run.stdout.is_empty());
}
#[test]
#[ignore = "uses local release SDK and rustc"]
fn native_record_loop_and_fuel() {
    let test = Fixture::linked(
        "move(s,i)={n:s.n+1, total:s.total+i*i}\nout fold(move, {n:0,total:0}, 1..input())",
    );
    let run = test.execute(&["--batch"], "-1\n5\n10\n");
    assert!(run.status.success());
    assert_eq!(run.stdout, b"0\n0\n5\n55\n10\n385\n");
    let run = test.execute(&["--input", "9999999"], "");
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run.stderr).contains("steps"));
    assert!(run.stdout.is_empty());
}
