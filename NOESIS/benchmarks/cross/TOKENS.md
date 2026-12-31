# NOESIS 0.5 token comparison

[中文版](TOKENS.zh-CN.md) · [Runtime comparison](README.md)

Across six arithmetic functions, NOESIS used **137 tokens** and Python used **136**. NOESIS saved four tokens each on the square and cubic sums, while its Fibonacci implementation used ten more. The choice of task, coding style and tokenizer can change the ranking.

## Six functions

We counted each code block separately with `tiktoken 0.14.0` and `o200k_base`, including a final LF. We excluded imports, callers, input/output wrappers, prompts and Markdown. Python assumes `math` is imported. We ran the four implementations on inputs 0 through 18. All 114 results per language agreed. These examples measure source length only. They cannot predict overall model cost or code generation accuracy.

| Function | NOESIS | Python | JavaScript | Rust |
|---|---:|---:|---:|---:|
| Affine | 12 | 13 | 15 | 20 |
| Sum of squares | 16 | 20 | 37 | 28 |
| Cubic sum | 27 | 31 | 48 | 43 |
| Even squares | 25 | 25 | 42 | 35 |
| Factorial | 11 | 11 | 36 | 21 |
| Fibonacci | 46 | 36 | 49 | 55 |
| Total | 137 | 136 | 227 | 202 |

## Complete programs

The 17 [showcase programs](../../showcase) include input and output. Their LF-normalized source took **691 tokens**. Encoding each compiled NSB graph as standard Base64 took **1,867 tokens** in total, about 2.70 times as many. For this tokenizer, sending readable source through a text channel costs fewer tokens.

| File | Source | NSB in Base64 |
|---|---:|---:|
| count.ns | 34 | 119 |
| curve.ns | 42 | 81 |
| fib.ns | 50 | 80 |
| grade.ns | 59 | 96 |
| growth.ns | 15 | 67 |
| invariant.ns | 32 | 81 |
| ledger.ns | 60 | 142 |
| model.ns | 52 | 73 |
| pipeline.ns | 42 | 120 |
| polynomial.ns | 31 | 191 |
| residual.ns | 35 | 92 |
| short_circuit.ns | 43 | 230 |
| slope.ns | 22 | 72 |
| squares.ns | 29 | 160 |
| stats.ns | 66 | 105 |
| transform.ns | 33 | 63 |
| volume.ns | 46 | 95 |
| Total | 691 | 1867 |

## Reproduce the counts

Run from the repository root with Python 3.10 or later. The first run may download the tokenizer vocabulary. The [checker](tokens.py) reads the displayed snippets as text, compares the two editions and verifies both tables against the snippets and the tracked showcase files. It does not execute the snippets.

```sh
python -m pip install tiktoken==0.14.0
python NOESIS/benchmarks/cross/tokens.py
```

## Affine

NOESIS

~~~noesis
affine(x) = 7*x + 3
~~~

Python

~~~python
def affine(x):
    return 7*x + 3
~~~

JavaScript

~~~javascript
function affine(x) {
  return 7*x + 3;
}
~~~

Rust

~~~rust
fn affine(x: u64) -> u64 {
    7*x + 3
}
~~~

## Sum of squares

NOESIS

~~~noesis
squares(n) = sum(i*i for i in 1..n)
~~~

Python

~~~python
def squares(n):
    return sum(i*i for i in range(1, n+1))
~~~

JavaScript

~~~javascript
function squares(n) {
  let s = 0;
  for (let i = 1; i <= n; i++) s += i*i;
  return s;
}
~~~

Rust

~~~rust
fn squares(n: u64) -> u64 {
    (1..=n).map(|i| i*i).sum()
}
~~~

## Cubic sum

NOESIS

~~~noesis
polynomial(n) = sum(i**3 + 3*i**2 + 2*i for i in 1..n)
~~~

Python

~~~python
def polynomial(n):
    return sum(i**3 + 3*i**2 + 2*i for i in range(1, n+1))
~~~

JavaScript

~~~javascript
function polynomial(n) {
  let s = 0;
  for (let i = 1; i <= n; i++) s += i**3 + 3*i**2 + 2*i;
  return s;
}
~~~

Rust

~~~rust
fn polynomial(n: u64) -> u64 {
    (1..=n).map(|i| i.pow(3) + 3*i.pow(2) + 2*i).sum()
}
~~~

## Even squares

NOESIS

~~~noesis
even_squares(n) = sum(i*i for i in 1..n if i % 2 == 0)
~~~

Python

~~~python
def even_squares(n):
    return sum(i*i for i in range(2, n+1, 2))
~~~

JavaScript

~~~javascript
function even_squares(n) {
  let s = 0;
  for (let i = 2; i <= n; i += 2) s += i*i;
  return s;
}
~~~

Rust

~~~rust
fn even_squares(n: u64) -> u64 {
    (2..=n).step_by(2).map(|i| i*i).sum()
}
~~~

## Factorial

NOESIS

~~~noesis
factorial(n) = product(1..n)
~~~

Python

~~~python
def factorial(n):
    return math.factorial(n)
~~~

JavaScript

~~~javascript
function factorial(n) {
  let p = 1;
  for (let i = 1; i <= n; i++) p *= i;
  return p;
}
~~~

Rust

~~~rust
fn factorial(n: u64) -> u64 {
    (1..=n).product()
}
~~~

## Fibonacci

NOESIS

~~~noesis
advance(s, i) = {current: s.next, next: s.current + s.next}
fib(n) = fold(advance, {current: 0, next: 1}, 1..n).current
~~~

Python

~~~python
def fib(n):
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a+b
    return a
~~~

JavaScript

~~~javascript
function fib(n) {
  let a = 0, b = 1;
  for (let i = 0; i < n; i++) [a, b] = [b, a+b];
  return a;
}
~~~

Rust

~~~rust
fn fib(n: u64) -> u64 {
    let (mut a, mut b) = (0, 1);
    for _ in 0..n {
        (a, b) = (b, a+b);
    }
    a
}
~~~
