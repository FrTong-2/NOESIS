# NOESIS 0.3　从定义到机器码

本页介绍 0.3 的基础用法。0.4 新增[精确数学运算](MATH.md)与宽整数执行，0.5 新增[求和公式优化](CLOSED_SUMS.md)与[乘除批处理实测](../benchmarks/precision/README.md)。示例目录有 17 个程序。Windows 发布包附带独立可执行示例。

[英文源码示例](../showcase/index.html) · [记事本版](../showcase/programs.txt) · [逐例结果](../showcase/report.json) · [0.3 端到端实测](NATIVE_SPEED.md)

## 先运行一个例子

在 Windows x64 包的 NOESIS 目录打开 PowerShell。以下三条命令分别执行源文件、已编译的图和独立程序，都会输出 `55`。

```powershell
.\nsrun showcase\squares.ns --input 5
.\nsrun showcase\squares.nsb --input 5
.\showcase\squares.exe --input 5
```

`nsrun` 在同一进程中编译并执行源码，不落地临时脚本。`nsbatch` 可以把一个源文件编译一次，用于一批输入。对多次调用，通常先从批处理开始。

```powershell
5, 10, 100 | .\nsbatch showcase\squares.ns --stats
5, 10, 100 | .\showcase\squares.exe --batch
```

依次输出 `55`、`385`、`338350`。独立程序适合放入别的目录使用，输入通过重复的 `--input` 或 `--batch` 提供。这里的 `.exe` 是控制台程序，从终端运行才能留住输出。

## 具名状态

同一时刻的各个量用记录 `{field: value}` 组织，点号选择字段。编译器为每个字段分配值和形状。程序执行时无需按字符串查找字段。下面的两个右值都读取更新前的 `s`。

```text
advance(s, i) = {current: s.next, next: s.current + s.next}
fib(n) = fold(advance, {current: 0, next: 1}, 1..n).current

out fib(input())
```

输入 `25` 输出 `75025`。当输入为 `0` 时，区间为空，初始状态的 `current` 就是结果。可对照[具名版本](../showcase/fib.ns)和[旧的下标版本](../readable/fibonacci.ns)。

下例在一次遍历里求出三个统计量。对区间 `1..5`，结果依次为 `5`、`15`、`55`。写 `result = fold(observe, initial, 1..input())` 和 `out result.squares` 可以只输出最后一项。

```text
observe(s, x) = {
    samples: s.samples + 1,
    sum: s.sum + x,
    squares: s.squares + x * x
}

initial = {samples: 0, sum: 0, squares: 0}
out fold(observe, initial, 1..input())
```

记录字段按声明顺序从左到右求值，可含整数、向量、矩阵和其他记录。字段名必须唯一。条件两侧以及 `fold` 前后的状态应有相同的字段名、顺序和形状。`out` 按声明顺序递归展开，矩阵按行输出。`nsc check` 列出输出字段。记录字段随源码保存在 `.nsp`，裸 `.nsb` 只含底层执行图。

## 管道和筛选

```text
even(x) = x % 2 == 0
square(x) = x * x

out sum(square(i) for i in 1..input() if even(i)) |> min(100)
```

输入 `8` 时，偶数 `2, 4, 6, 8` 的平方和为 `120`，经 `min(100)` 限制后输出 `100`。这里采用一个新运算符 `|>`。它按书写顺序串联函数，每一步都将上一步的结果作为第一个实参。

| 写法 | 等价含义 |
|---|---|
| `v |> f` | `f(v)` |
| `v |> f(a) |> g` | `g(f(v, a))` |
| `scores |> weighted(weights)` | `weighted(scores, weights)` |
| `a + b |> abs` | `abs(a + b)` |

管道优先级低于条件表达式，向左结合。右侧为函数名或函数调用。要继续做算术，可写 `(value |> abs) + 1`。推导式的迭代域中若有条件表达式或管道，需要用括号括起。管道在解析时转换成普通调用，输入只求值一次。已有的 `@` 表示点积或矩阵乘法，`..` 表示闭区间，`//` 表示向下取整的除法，`#` 仍为注释。

| 归约 | 规则 | 空集合 |
|---|---|---:|
| `sum` | 加总每项 | 0 |
| `product` | 连乘每项 | 1 |
| `count` | 统计非零项数量 | 0 |
| `any` | 遇到第一项真值即返回 1 | 0 |
| `all` | 遇到第一项假值即返回 0 | 1 |

五种归约都支持数组、闭区间和 `表达式 for 变量 in 数据 if 条件`。条件可省略。先检查条件，只有通过才执行该项表达式。短路作用于尚未求值的推导式，已构造好的数组各元素仍按顺序求值。例如 `any(12 // d >= 6 for d in [4, 2, 0])` 在 `d = 2` 时就得到答案，最后的除零不会执行。`count(x for x in [0, 7, 0])` 输出 `1`，要取得元素个数请用 `len`。

函数定义遵循词法作用域。为兼容旧程序，`any`、`all`、`count` 可继续作为旧定义名，普通调用仅看当前定义之前的声明。带 `for` 的归约语法固定使用内建规则。其他基本语法见[基础指南](READABLE.md)。

## 归档和调试

```powershell
.\nsc build showcase\stats.ns -o stats.nsp
.\nsc check stats.nsp
.\nsc dump stats.nsp --source -o recovered.ns
.\nsc dump stats.nsp --explain -o expanded.nsa
.\nsc build expanded.nsa -o stats.nsb
.\nsc graph stats.nsp -o stats.svg
.\nsdebug showcase\stats.ns --input 5 --command "break line 2" --command continue --command source
```

`.nsp` 同时保存源码和执行图。加载时会重新编译并比较规范的 NSB 字节，发现差异拒绝运行。压缩实现可以产生不同的压缩字节。`--source` 写回的原始源码保留所有空格、注释、BOM 和换行。`--explain` 标注产生每个节点的行、列以及外层调用行。`nsread.exe` 可单独查看源码和图，查看器的结构检查不代替编译器的一致性检查。

`nsasm`、`nsverify`、`nsdump`、`nsgraph`、`nsdebug` 分别调用 `nsc build`、`check`、`dump`、`graph`、`debug`。交互调试可用 `break line 2`、`break 8`、`step`、`next`、`continue`、`source`、`state`、`list`、`save file.json`、`restore file.json` 和 `quit`。保存的检查点包含输入，恢复时按当前预算和权限重放。SVG 限 1,536 个节点，较大的图使用 `--format dot`。

## 编译为独立机器码

编译器和运行器是原生 Rust 工具。编译 `.nsb`、读写 `.nsp`、运行、批处理、画图和调试都不依赖 Python 或已安装的 Rust。构建新的机器码文件另需本机 `rustc`、链接器和匹配的编译库。当前工作区提供本地工具链，`nsc.cmd native` 会优先使用它。Windows 包中的示例程序已生成，可直接使用。

```powershell
.\nsc native showcase\stats.ns -o my_stats.exe
.\my_stats.exe --input 5
5, 10, 100 | .\my_stats.exe --batch
```

输出名须未占用。Windows 目标需以 `.exe` 结尾。编译器读取已验证的图，按基本块生成带溢出检查的整数运算和分支，再交给 `rustc -O` 编译链接。代码生成只使用图的数值字段和固定模板。运行时若超出有符号 64 位、触发潜在错误或遇到不支持的指令，放弃尚未提交的输出，回到内嵌 NVM 重算本次输入。大整数仍受 4,096 位限制。默认每行 1,000,000 个逻辑步骤、1 MiB 输出。需要自定义资源限制、轨迹或改图权限时使用 `nsrun`。

本版 AOT 适用于不超过 2,048 个节点且规范 NSB 帧不超过 128 KiB 的图。更大的程序继续使用 `.nsb`。源码上限 1 MiB，262,144 个词法单元，语法树高最多 96 层，函数展开最多 48 层，展开表达式深度最多 192，另有静态工作量、记录嵌套及 256 个物理寄存器限制。没有动态堆记录、浮点运算或递归函数。

## 从源码构建

在其他机器上生成 `.exe`，建议使用本机工具链重新构建匹配的库和工具。Rust 依赖由 Cargo.lock 固定，首次构建需要下载尚未缓存的依赖。工作区已经缓存，允许在下列 Cargo 命令加 `--offline`。

```powershell
. .\env.ps1
cargo build --release --locked --lib --bins
cargo test --release --locked -- --include-ignored
```

第二条测试命令包含实际链接和脱离工具链执行的测试。`node build_showcase.cjs` 只在重新生成离线示例网页时需要，`node tests/semantics.cjs` 校验网页逻辑。Python 保留给 0.2 参考实现、构图 SDK 与跨语言对照，旧 Python 解析器不支持 0.3 新语法。
