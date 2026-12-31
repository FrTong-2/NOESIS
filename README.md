<p align="center">
  <img src="NOESIS/brand/noesis.png" width="210" alt="NOESIS">
</p>

<p align="center"><strong>Write the math. Run it exactly. Inspect every step.</strong></p>
<p align="center">
  <a href="https://frtong-2.github.io/NOESIS/"><strong>▶ Open Playground</strong></a> ·
  <a href="NOESIS/docs/LANGUAGE.md">Language guide</a> ·
  <a href="https://github.com/FrTong-2/NOESIS/releases">Windows downloads</a> ·
  <a href="NOESIS/README.md">中文版</a>
</p>

NOESIS is an experimental language for exact integer computation. Its compiler
turns expressions into a graph you can inspect, run or compile to a standalone
program. Try the examples in your browser without installing anything.

## A sum without a loop

The [polynomial example](NOESIS/showcase/polynomial.ns) describes a cost per
item and sums it over an inclusive interval.

```text
cost(i) = i**3 + 3*i**2 + 2*i

out sum(cost(i) for i in 1..input())
```

[Run this example →](https://frtong-2.github.io/NOESIS/#polynomial)  Toggle **Optimize** and run again.

| Input | Output | Original steps | Optimized steps |
| ---: | ---: | ---: | ---: |
| 1,000 | `251502751500` | 13,007 | **34** |
| 50,000 | `1562687506875075000` | 650,007 | **34** |

The compiler recognizes a polynomial and generates an equivalent formula.
At one billion items it still takes 34 instructions, though wider integers
can increase the time spent on each operation.

## Explore NOESIS

| [Derivatives ↗](https://frtong-2.github.io/NOESIS/#slope) | [Matrix powers ↗](https://frtong-2.github.io/NOESIS/#transform) | [Recurrences ↗](https://frtong-2.github.io/NOESIS/#fib) |
| --- | --- | --- |
| `diff(loss, x)` | `matpow(step, 12) @ state` | `fold(advance, initial, 1..n)` |
| Compute a value and slope together. | Apply a transformation 12 times. | Update a record at each step. |

[Syntax reference](NOESIS/docs/LANGUAGE.md) · [17 examples](NOESIS/showcase) · [Contributing](NOESIS/CONTRIBUTING.md) · [MIT license](LICENSE)

<details>
<summary><strong>Local build, tests and downloads</strong></summary>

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

</details>

<details>
<summary><strong>Implementation notes and research</strong></summary>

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

</details>

## Scope

Version 0.5 is a research prototype. Each integer, including every intermediate,
is limited to 4,096 magnitude bits. Overflow produces an error. The runtime has
explicit step and memory budgets. Differentiation is limited to supported
integer polynomials. Performance results depend on the workload, hardware and
input format.
