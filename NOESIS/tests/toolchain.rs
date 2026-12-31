//! End-to-end standalone checks. No compiler, Python executable or helper on PATH.
use noesis_nvm::{compiler, formats};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "ns cli-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn invoke(&self, exe: &str, args: &[&str], ok: bool) -> Output {
        let out = Command::new(exe)
            .current_dir(&self.0)
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            ok,
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }
    fn compile(&self, args: &[&str]) -> Vec<u8> {
        self.invoke(env!("CARGO_BIN_EXE_nsc"), args, true).stdout
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        // Only files created in the new, private working directory.
        for item in fs::read_dir(&self.0).unwrap().flatten() {
            let _ = fs::remove_file(item.path());
        }
        let _ = fs::remove_dir(&self.0);
    }
}
const RUN: &str = env!("CARGO_BIN_EXE_nsrun");
const NSC: &str = env!("CARGO_BIN_EXE_nsc");

#[test]
fn compile_bundle_execute_inspect_without_helpers() {
    let dir = Scratch::new();
    let raw="\u{feff}# retain spaces  \r\nsquare(x) = x*x\r\nout sum(square(i) for i in 1..input() if i%2) |> min(100)  ";
    fs::write(dir.file("two words.ns"), raw).unwrap();
    dir.compile(&["build", "two words.ns", "-o", "main.nsp"]);
    dir.compile(&["build", "main.nsp", "-o", "main.nsb"]);
    assert_eq!(
        dir.compile(&["dump", "main.nsp", "--source"]),
        raw.as_bytes()
    );
    dir.compile(&["dump", "main.nsp", "--explain", "-o", "expanded.nsa"]);
    dir.compile(&["build", "expanded.nsa", "-o", "reassembled.nsb"]);
    assert_eq!(
        fs::read(dir.file("main.nsb")).unwrap(),
        fs::read(dir.file("reassembled.nsb")).unwrap()
    );
    for name in ["two words.ns", "main.nsp", "main.nsb", "expanded.nsa"] {
        assert_eq!(
            dir.invoke(RUN, &[name, "--input", "5"], true).stdout,
            b"35\n"
        );
    }
    assert!(String::from_utf8(dir.compile(&["check", "main.nsp"]))
        .unwrap()
        .contains("source OK"));
    assert!(
        String::from_utf8(dir.compile(&["graph", "main.nsp", "--format", "dot"]))
            .unwrap()
            .contains("digraph")
    );
    assert!(String::from_utf8(dir.compile(&["graph", "main.nsp"]))
        .unwrap()
        .contains("<svg"));
    dir.invoke(NSC, &["dump", "main.nsb", "--source"], false);
    dir.invoke(NSC, &["build", "main.nsp", "-o", "main.nsp"], false);
    assert_eq!(
        dir.compile(&["dump", "main.nsp", "--source"]),
        raw.as_bytes()
    );
}

#[test]
fn verified_archives_cannot_substitute_a_different_graph() {
    let dir = Scratch::new();
    let other = compiler::compile(b"out 2").unwrap();
    fs::write(
        dir.file("bad.nsp"),
        formats::pack(b"out 1", &other.program).unwrap(),
    )
    .unwrap();
    for exe in [RUN, env!("CARGO_BIN_EXE_nsbatch"), NSC] {
        let args: &[&str] = if exe == NSC {
            &["check", "bad.nsp"]
        } else {
            &["bad.nsp"]
        };
        let out = dir.invoke(exe, args, false);
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("mismatch"));
    }
}

#[test]
fn call_chain_and_location_survive_native_execution() {
    let dir = Scratch::new();
    let file = Path::new("diagnostic.ns");
    let source = "inverse(x) = 1 // x\nout inverse(input())";
    fs::write(dir.0.join(file), source).unwrap();
    let out = dir.invoke(RUN, &["diagnostic.ns", "--input", "0"], false);
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(out.stdout.is_empty());
    assert!(
        err.contains("diagnostic.ns:1:") && err.contains("[2]"),
        "{err}"
    );
    let trace = dir.invoke(RUN, &["diagnostic.ns", "--input", "1", "--trace"], true);
    assert!(String::from_utf8(trace.stderr)
        .unwrap()
        .contains("\"calls\":[2]"));
}
