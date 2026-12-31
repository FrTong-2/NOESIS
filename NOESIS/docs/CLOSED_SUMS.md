# Exact polynomial sums in NOESIS 0.5

The compiler lowers a supported sum to a fixed number of ordinary NSB
instructions. It can handle `sum(1..n)`, a comprehension over `1..n`, or a
single named unary function applied directly to the iteration variable.
The compiler inspects the function body. Names such as `square` have no special meaning.

```text
cost(i) = i**3 + 3*i**2 + 2*i
out sum(cost(i) for i in 1..input())
```

## Recognition and proof

The [recognizer](../vm/compiler/formula.rs) accepts the variable, positive
integer literals, addition, multiplication and literal powers 1 through 3.
It constructs up to four coefficients by checked addition and convolution.
Degree above three, coefficient overflow beyond u64, or more than 128 visited
expression nodes causes a fallback. The original lowering must pass type and
expansion checks. If the new graph exceeds a resource limit, the compiler
keeps the validated original.

For n below 1 the interval is empty and the result is zero. For n ≥ 1 let
Sₖ be the sum of the k-th powers of the first n positive integers.

| k | Sₖ |
| --- | --- |
| 0 | n |
| 1 | T = n(n+1)/2 |
| 2 | T(2n+1)/3 |
| 3 | T² |

Each expression is zero at n = 0 and its difference between n and n−1 is nᵏ.
Induction establishes the identities. Linearity of finite sums gives the
answer as the sum of the nonzero coefficients multiplied by their Sₖ.

**Why the rewrite preserves bit limits.** For i ≥ 1 every accepted subtree
evaluates to at least 1. Each parent is at least as large as each child.
The original sum therefore bounds its terms, intermediate values and partial
sums. The rewrite only computes the moments it needs. It evaluates n = 1
separately, so even a one-bit budget can succeed without materializing 2 or 3.
For n ≥ 2 the following bounds hold.

- Divide the even member of n and n+1 by two before multiplying. Both original
  factors fit whenever T fits.
- For squares write T = 3q+r and k = 2n+1. Compute `q*k + r*(k//3)`.
  If r is nonzero, 3 divides k because 3 divides T*k. Every intermediate,
  including k, is at most S₂. The direct numerator could exceed the bit limit.
- Cubes use T². All weighted moments and their partial sums are nonnegative and
  bounded by the final answer.

If the exact answer exceeds the bound, neither graph can return it successfully.
For normal completion, results and input consumption agree. Step budgets,
register counts, node IDs and failure locations can differ. Complexity is
constant in **arithmetic operations** for a fixed polynomial, with width-dependent
integer costs. Tiny ranges may cost more after rewriting.

Filters, additional input, global coefficients, subtraction, division,
zero factors and unsupported calls keep their loops. For example,
`0*(i**3)` must still evaluate its cube and report an intermediate overflow.
The upper bound is evaluated exactly once. [Differential tests](../tests/formula.rs)
cover signed endpoints, reduced bit budgets, nested scopes and 4,096-bit boundaries.

## Check the graph

From the NOESIS directory in the Windows package or after a release build, run

```powershell
.\nsc.cmd check showcase\polynomial.ns
.\nsrun.cmd showcase\polynomial.ns --input 1000 --stats
.\nsrun.cmd showcase\polynomial.ns --input 1000 --stats --no-opt
.\nsc.cmd dump showcase\polynomial.ns --explain
.\nsdebug.cmd showcase\polynomial.ns --input 5 --no-opt --command "break line 1" --command continue
```

`closed_sums=1` reports a single rewrite. `--no-opt` disables source
optimizations. `--slow` runs the compiled graph through the reference VM.
An archived .nsp retains its original graph after byte-for-byte verification.

| Program | n | Plain steps | Optimized steps |
| --- | ---: | ---: | ---: |
| [Squares](../showcase/squares.ns) | 2 | 17 | 27 |
| Squares | 100,000 | 500,007 | 27 |
| [Cubic](../showcase/polynomial.ns) | 1,000 | 13,007 | 34 |
| Cubic | 50,000 | 650,007 | 34 |
| Cubic | 10³⁰ | unmeasured | 34 |

The [verification script](../benchmarks/precision/recheck.py) checks all answers
against independent Python integer formulas, including n = 10³⁰. It compares
the plain graph where the default step budget is sufficient.

## Signed decimal streams

Windows x64, CPython 3.14.3 with `-S`, six rotated rounds after one warmup.
Each sample starts one process, reads 16,384 signed pairs, and emits every
result in decimal. The same precompiled graph is used by both NOESIS versions.
The script checks all bytes against independent reference answers.

| Operation | NOESIS 0.4 | NOESIS 0.5 | CPython | CPython time / 0.5 time |
| --- | ---: | ---: | ---: | ---: |
| Multiplication | 410.82 ms | 134.91 ms | 397.18 ms | 2.94× |
| Floor division | 370.14 ms | 143.10 ms | 362.53 ms | 2.53× |

The [decimal conversion code](../vm/decimal.rs) reads groups of 19 digits
and formats wide outputs in base 10¹⁷ using precomputed powers of 2⁶⁴.
The [wide executor](../vm/wide.rs) also recognizes signed powers of two,
negative scalar factors and quotients with numerator magnitude below the
divisor magnitude. Random operands rarely hit those special cases. The
end-to-end timings include conversion and pipes and cannot establish the
speed of an isolated arithmetic instruction.

Run `py -m benchmarks.precision.recheck` after building. Pass
`--previous PATH` to include an older target/release directory. Results
go to a new JSON file. [Raw samples](../benchmarks/precision/release-05.json)
include input, output and executable hashes. Compare the [0.4 measurements](../benchmarks/precision/sustained-release.json)
for identical input and output hashes.

**Windows distribution check.** The packaged executables were rebuilt with
local paths remapped and symbols stripped. A [second run](../benchmarks/precision/public-05.json)
records their SHA-256 hashes. Multiplication took 135.63 ms against 396.41 ms
for CPython (2.92×). Division took 145.55 ms against 362.43 ms (2.49×).
Both runs used identical input and output bytes.
