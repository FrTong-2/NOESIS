# NOESIS 0.5 的 Token 用量对比

[English](TOKENS.md) · [运行速度对比](README.md)

六个算术函数合计，NOESIS 用了 **137 个 Token**，Python 用了 **136 个**。其中平方和与三次多项式求和各省了 4 个，斐波那契递推多用了 10 个。选择不同的任务、代码风格或分词器，排名都可能变化。

## 六个函数的对照

用 `tiktoken 0.14.0` 的 `o200k_base` 分词器单独统计每段代码，保留末尾一个 LF 换行。不计导入、调用代码、输入输出包装、提示词和 Markdown 标记。Python 假设已导入 `math`。四种语言都用 0 到 18 的整数逐一测试，每种语言的 114 个结果全部一致。本实验只衡量源码长度，无法据此推断模型的总体使用成本或生成代码的准确率。

| 函数 | NOESIS | Python | JavaScript | Rust |
|---|---:|---:|---:|---:|
| 仿射函数 | 12 | 13 | 15 | 20 |
| 平方和 | 16 | 20 | 37 | 28 |
| 三次多项式求和 | 27 | 31 | 48 | 43 |
| 偶数平方和 | 25 | 25 | 42 | 35 |
| 阶乘 | 11 | 11 | 36 | 21 |
| 斐波那契递推 | 46 | 36 | 49 | 55 |
| 合计 | 137 | 136 | 227 | 202 |

## 17 个完整程序

这组[示例程序](../../showcase)包含输入和输出。源码统一使用 LF 换行，合计 **691 个 Token**。将每份编译后的 NSB 计算图分别转成标准 Base64 文本，合计 **1,867 个 Token**，约为源码的 2.70 倍。使用这个分词器通过文本传递程序时，直接发送可读源码更省 Token。

| 文件 | 源码 | NSB 转 Base64 |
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
| 合计 | 691 | 1867 |

## 如何复测

在仓库根目录使用 Python 3.10 或更高版本运行以下命令。首次运行可能需要下载分词词表。[复测脚本](tokens.py)读取两版报告中的代码文本，核对两版示例是否一致，并用示例源码和仓库中的程序文件验证两张表。脚本不会执行文档中的代码。

```sh
python -m pip install tiktoken==0.14.0
python NOESIS/benchmarks/cross/tokens.py
```

## 仿射函数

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

## 平方和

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

## 三次多项式求和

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

## 偶数平方和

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

## 阶乘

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

## 斐波那契递推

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
