<p align="center">
  <img src="NOESIS/brand/noesis.png" width="196" alt="NOESIS">
</p>

<h1 align="center">NOESIS</h1>

[Windows downloads](https://github.com/FrTong-2/NOESIS/releases) · [中文指南](NOESIS/README.md) · [Examples](NOESIS/showcase) · [Contributing](NOESIS/CONTRIBUTING.md) · [MIT license](LICENSE)

NOESIS is an experimental programming language for exact integer computation.
It compiles readable expressions into a graph that you can inspect, execute,
step through, or compile to a standalone program. The project explores whether
the same representation can help people and AI systems check generated code.
Its effect on AI coding accuracy remains an open question.

## A sum without a loop

The [polynomial example](NOESIS/showcase/polynomial.ns) describes a cost per
item and sums it over an inclusive interval.

```text
cost(i) = i**3 + 3*i**2 + 2*i

out sum(cost(i) for i in 1..input())
```

At 1,000 items the answer is `251502751500`. The unoptimized graph executes
13,007 instructions. The compiler recognizes the polynomial and computes
the same answer in 34 instructions. At one billion items it still takes 34
instructions, though individual arithmetic operations cost more as integers grow.

## Build and run

Use stable Rust, Cargo and a native linker. Start at the repository root.
The first build downloads the dependencies in `Cargo.lock`.

```sh
cd NOESIS
cargo build --locked --release --lib --bins
cargo run --locked --quiet --release --bin nsrun -- showcase/polynomial.ns --input 1000 --stats
cargo run --locked --quiet --release --bin nsrun -- showcase/polynomial.ns --input 1000 --stats --no-opt
cargo test --locked --release -- --include-ignored
```

Windows x64 is tested locally. The [CI workflow](.github/workflows/ci.yml)
also targets Ubuntu. Python is optional for reference tests and benchmarking.
The source archive excludes executables. The Windows package includes the
native tools and viewers, so you can run `.\nsrun.cmd showcase\slope.ns --input 5`
from its `NOESIS` directory without a compiler. Building new standalone
executables with `nsc native` requires Rust and a matching library build.

## Explore the implementation

| Question | Starting point |
| --- | --- |
| Which sums can be simplified safely? | [Rules, proof and measurements](NOESIS/docs/CLOSED_SUMS.md) |
| How do I compute a derivative? | [Source example](NOESIS/showcase/slope.ns) and [differentiation pass](NOESIS/vm/compiler/diff.rs) |
| How do the compiler and runtime communicate? | [NSB format](NOESIS/BINARY_FORMAT.md) and [VM](NOESIS/vm/lib.rs) |
| Can I recover the original source? | [.nsp packages](NOESIS/docs/NSP.md) retain source and graph. A standalone .nsb contains the graph only. |
| How do I reproduce the timings? | [Signed integer benchmark](NOESIS/benchmarks/precision/recheck.py) and [Windows distribution samples](NOESIS/benchmarks/precision/public-05.json) |
| How does it compare with Rust, JavaScript and Python? | [Four-language comparison](NOESIS/benchmarks/cross/README.md) and [source files](NOESIS/benchmarks/cross) |
| How many tokens do the examples use? | [Token counts for six functions and 17 programs](NOESIS/benchmarks/cross/TOKENS.md) |

Open [the local gallery](NOESIS/showcase/index.html) in a browser after
downloading the source. It includes 17 examples with node counts and source
locations. The [legacy gallery](NOESIS/readable/index.html) preserves earlier graphs.

## Scope

Version 0.5 is a research prototype. Each integer, including every intermediate,
is limited to 4,096 magnitude bits. Overflow produces an error. The runtime has
explicit step and memory budgets. Differentiation is limited to supported
integer polynomials. Performance results depend on the workload, hardware and
input format.
