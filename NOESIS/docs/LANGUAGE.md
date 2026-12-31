# NOESIS 0.5 language guide

[Open Playground](https://frtong-2.github.io/NOESIS/) · [中文版](LANGUAGE.zh-CN.md) · [All examples](../showcase/programs.txt)

## 1. Run a program

Paste this into the editor, enter `5` in **Input** and press **Run** or Ctrl/⌘ + Enter. You should see `55`.

```text
square(x) = x*x
n = input()
out sum(square(i) for i in 1..n)
```

Change `5` to `10` and run again to get `385`. Each `input()` consumes one signed decimal integer. Separate multiple inputs with spaces. Each `out` prints the resulting integers on separate lines. A program needs at least one `out`.

## 2. Values, functions and conditions

```text
# Floor division
safe(a, b) = a // b if b != 0 else 0
x = -7
out safe(x, 3)
out safe(x, 0)
```

This prints `-3` and `0`. Only the chosen branch runs. Both branches must have the same shape. Zero is false. Comparisons and logical operators return 0 or 1. Use `a < x and x < b` for a bounded test.

- Bind a name once with `=`. Use `==` to compare. Names are case-sensitive. `#` starts a line comment. Newlines separate statements outside brackets.
- Define functions before use. Arguments evaluate once from left to right. A function sees its parameters and earlier global bindings. Use `fold` for recurrence. Recursive calls are unsupported.
- `value |> f(a)` means `f(value, a)`. For example, `-7 |> abs |> min(5)` gives `5`.

**Precedence** from high to low. Use parentheses to make intent clear.

1. Calls, field access and indexing
2. `**`, then unary `+` and `-`. `-2**2` is `-4`.
3. `*` `@` `//` `%`
4. `+` `-`
5. `..`
6. `==` `!=` `<` `<=` `>` `>=`
7. `not`, then `and`, then `or`
8. `a if condition else b`
9. `|>`

## 3. Ranges and reductions

```text
out sum(i*i for i in 1..6 if i % 2 == 0)
out product(1..5)
out count([0, 7, 0])
out any(12 // d >= 6 for d in [4, 2, 0])
```

The results are `56`, `120`, `1` and `1`. The final example stops at 2 and never divides by zero. `1..6` includes both endpoints. Ranges advance by one and are empty if the upper bound is smaller. Pass a range to a reduction or `fold` before printing it.

| Operation | Meaning | Empty input |
|---|---|---:|
| `sum` | Add all terms | 0 |
| `product` | Multiply all terms | 1 |
| `count` | Count nonzero terms | 0 |
| `any` | Stop at the first true term | 0 |
| `all` | Stop at the first false term | 1 |

All five accept arrays, ranges or comprehensions. An optional `if` filter is evaluated before its term. An already constructed array has evaluated all its elements.

## 4. Vectors and matrices

```text
A = [[1, 1], [0, 1]]
v = [3, 4]
out matpow(A, 12) @ v
out A[0, 1]
```

The output is `51`, `4` and `1`. Arrays have fixed shapes. Matrix rows must have equal lengths. Indices must be zero-based nonnegative integer literals. Output visits matrix elements row by row.

- `+ - * // %` operate elementwise on equal shapes or broadcast a scalar. `//` rounds down. Nonzero remainders have the divisor's sign.
- `@` contracts matching dimensions. `dot(u,v)` computes a vector dot product. `outer(u,v)` produces the outer product.
- `len(A)` gives the first dimension. `transpose(A)` transposes a matrix. `trace(A)` and `det(A)` take square matrices. The determinant supports up to 8 × 8.
- `A**k` raises each element to a power. `matpow(A,k)` raises a square matrix to a power. Use a literal exponent from 0 through 4096. `sumsq(v)` sums squared entries.

## 5. Records and state

```text
advance(s, i) = {current: s.next, next: s.current + s.next}
initial = {current: 0, next: 1}
out fold(advance, initial, 1..10).current
```

This prints `55`. `fold(step, initial, data)` calls `step(state, item)` for each item. Both fields read the preceding state. Preserve field names, order and shapes. An empty domain returns the initial value. Use `.field` to select a member or print a complete record in declaration order.

## 6. Polynomials and derivatives

```text
curve(x) = poly([2, 0, -3, 1], x)
p = diff(curve, 3)
out p.value
out p.slope
```

Coefficients go from highest power to constant. For 2x³ − 3x + 1 at x = 3, the value is 46 and the derivative is 51. `diff` accepts a named one-argument polynomial function. Read inputs outside that function. Division, branching and remainder are outside the supported derivative rules.

## 7. Inspect a run

Open [the cubic sum](https://frtong-2.github.io/NOESIS/#polynomial), keep input `1000` and switch **Optimize** off. Press **Run**. Both graphs return `251502751500`. The instruction count changes from 34 to 13,007. **Instructions** lists the graph in node order. A node may execute many times.

The browser runs the Rust compiler and VM locally in a worker. Each integer, including intermediate results, is limited to 4,096 magnitude bits. The browser allows 1,000,000 steps and 128 KiB of combined source and input. The page stops a worker after 12 seconds including initial loading. Save your edits as `.ns` before reloading.

[Optimization rules](CLOSED_SUMS.md) · [Graph format](../BINARY_FORMAT.md) · [Playground build](../playground/README.md)
