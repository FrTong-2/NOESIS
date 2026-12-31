# Contributing to NOESIS

Run commands from the directory containing `Cargo.toml`. The current compiler
and VM live in [vm/](vm/). The [Python reference implementation](noesis/)
supports the older readable syntax and provides an independent check of NSB
execution.

## Build and test

Use stable Rust with a native linker. On Windows, use the MSVC toolchain
with the Visual Studio C++ build tools and Windows SDK. The full checks also
use Python 3.12 and Node.js 22. The tests run directly from the checkout
without a pip or npm installation.

```sh
cargo build --locked --release --lib --bins
cargo test --locked --release -- --include-ignored
python -m unittest -v
node tests/replay.cjs
node tests/semantics.cjs
```

Build first so the native linking tests can find the release library and
the Python tests can run the Rust executable. Keep Cargo's default `target/`
directory. In PowerShell, set `$env:PYTHONUTF8 = "1"` before running Python.

The CI workflow in the parent repository schedules these checks on Windows
and Ubuntu. The Ubuntu job is a portability check. To reproduce it on Linux,
install a system C linker, use `python3` if needed, and run the commands above.
Try `./target/release/nsrun showcase/slope.ns --input 5` and check for `14`
and `6` on separate lines. The Windows launchers and graphical viewers are
outside the Linux check.

## Submit a change

- Include a small reproducer, expected and observed results, your OS, and
  `rustc -V` when reporting a bug.
- Add a regression test under [tests/](tests/) for behavior changes. Update
  the [language specification](SPEC.md) or [binary format](BINARY_FORMAT.md)
  when changing a public contract.
- Keep the checked-in `.nsb` and `.nsp` test fixtures with their sources.
  Preserve the exact bytes of `.ns` files when testing archive round trips.
- In your pull request, describe the change and list the checks you ran.
  Leave local toolchains, executables and build directories out of the diff.
