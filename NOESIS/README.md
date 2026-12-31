<p align="center">
  <img src="brand/noesis.png" width="210" alt="NOESIS">
</p>

<p align="center"><strong>用可读的数学表达式描述计算，查看编译器如何执行每一步。</strong></p>
<p align="center">
  <a href="https://frtong-2.github.io/NOESIS/"><strong>▶ 在线运行</strong></a> ·
  <a href="docs/LANGUAGE.zh-CN.md">语法手册</a> ·
  <a href="https://github.com/FrTong-2/NOESIS/releases">Windows 版</a> ·
  <a href="docs/LANGUAGE.md">English</a>
</p>

## 第一个 NOESIS 程序

打开[在线实验室](https://frtong-2.github.io/NOESIS/#polynomial)，直接修改代码或输入，无需安装。点击「运行」查看结果，切换「自动优化」后再次运行，对比两次执行步数。

0.5 会把符合条件的区间求和编译成等价的整数公式。以[三次多项式求和](showcase/polynomial.ns)为例，输入 1000 时，逐项累加和公式都得到 `251502751500`，执行步数从 13,007 降到 34。详见[中文数学指南](docs/MATH.md)和[推导与测试记录](docs/CLOSED_SUMS.md)。

从 Git 获取源码时，请先进入 `NOESIS` 并执行 `cargo build --release --locked --lib --bins`。Windows 发布包已带编译器、运行器和查看器，解压后可直接使用。

NOESIS 是一门实验性计算语言。`.ns` 源码可以直接运行、编译为 NSB 1.0 图或生成独立的本机程序。日常编译、运行和调试均无需 Python。0.4 增加了整数幂、多项式求导、矩阵幂、行列式、循环优化和宽整数加速。

```text
loss(x) = (x - 3)**2 + 2*x

out diff(loss, input())
```

[运行上面的求导示例](https://frtong-2.github.io/NOESIS/#slope)，输入 `5`，依次输出函数值 `14` 和导数 `6`。下载后用浏览器打开 [17 个离线示例](showcase/index.html)，可以对照源码、计算节点和执行步数，也可以直接读[英文源码合集](showcase/programs.txt)。Windows 发布包内双击 `nsread.exe` 可查看 `.ns`、`.nsp` 和 `.nsb`。在 NOESIS 目录打开 PowerShell 即可试算。

```powershell
.\nsrun showcase\slope.ns --input 5
.\nsrun showcase\invariant.ns --input 3 --input 7 --input 100 --stats
.\nsrun showcase\invariant.ns --input 3 --input 7 --input 100 --no-opt --stats
.\nsrun showcase\transform.ns
25, 150, 2000 | .\nsbatch showcase\fib.ns --stats
.\nsrun showcase\stats.ns --input 5
.\nsc build showcase\fib.ns -o my_fib.nsb
.\nsrun my_fib.nsb --input 25
5, 10, 100 | .\nsbatch showcase\squares.ns --stats
.\showcase\fib.exe --input 150
```

**保存与运行**　`.\nsc build showcase\stats.ns -o stats.nsp` 完整保留源码和执行图，`.\nsdump stats.nsp --source -o restored.ns` 可逐字节恢复源码。已有的单独 `.nsb` 只能还原节点。详见[原生工具与新语义](docs/NATIVE.md)、[执行与编译耗时](docs/NATIVE_SPEED.md)、[基础语法](docs/READABLE.md)和[归档格式](docs/NSP.md)。

**机器码**　Windows x64 包可直接运行、编译 NSB、检查归档、画图与调试，不要求安装 Python 或 Rust。`showcase` 里的 `polynomial.exe`、`slope.exe`、`growth.exe`、`squares.exe`、`fib.exe` 和 `stats.exe` 均可单独携带。生成新的机器码文件使用 `.\nsc native showcase\stats.ns -o my_stats.exe`。这一步需要匹配的 Rust 工具链、链接器和本机编译库。若工具链版本不同，请先用本机 Cargo 重新构建。输出文件名须未占用。

**旧版兼容**　[20 个先前的可读示例](readable/index.html)保留原有归档和节点编号。使用 0.5 重新编译其中部分求和源码会生成更短的执行路径。

**深入执行过程**　打开 [20 个底层程序的轨迹回放](examples/index.html)，选择示例，用滑块查看实际访问的节点。也可查看 [阶乘计算图](examples/06_factorial.svg)、[运行时造图后的计算图](examples/18_builder.published.svg) 和 [逐例实测数据](examples/report.json)。回放页不联网，展示预先记录的轨迹。

## 查看 .nsb 代码

Windows 下双击本目录的 `nsview.exe`，选择示例，或把任意 `.nsb` 文件拖入窗口。也可右键文件，选择“打开方式”，再选择本目录的 `nsview.exe`。查看器只读取和校验程序，不执行任何节点。中文说明由查看器生成，可以关闭。按 Ctrl+O 打开，按 Ctrl+S 另存到新的 `.txt` 或 `.nsa` 文件。

只想读示例可以直接用记事本打开 [示例代码.txt](示例代码.txt)。原作者的注释保存在同名 `.nsa` 中，二进制不保留注释。命令行用户可用 `.\nsdump examples\06_factorial.nsb`。在 Windows 上从源码构建查看器可运行 `.\viewer\build.ps1`，再用 PowerShell 7 执行 `.\viewer\check.ps1 -ExportText` 比对反汇编并重新生成合集。

## 在本机运行

在本目录打开 PowerShell。若从仓库根目录开始，先执行 `Set-Location .\NOESIS`。

```powershell
.\nsrun examples\01_hello.nsb
.\nsrun examples\02_add.nsb --input 17 --input 25
.\nsrun examples\06_factorial.nsb --stats
.\nsrun examples\18_builder.nsb --allow-build --stats
.\nsrun examples\20_self.nsb
```

依次输出 `Hello World!`、`42`、`3628800`、`42` 和 `42`。统计发往标准错误。第 18 例须显式授予创建节点权限，省略开关应当失败，退出码为 2。其余示例默认没有代码写权限。第 2 例读两个整数，输入通过重复 `--input` 传入。

Windows 的 `.cmd` 入口使用 `target\release` 下的原生程序。在其他系统用 Cargo 构建后，直接调用 `target/release/nsc`、`target/release/nsrun` 和 `target/release/nsbatch`。Python 3.10+ 参考机与 `pip install .` 安装的命令保留在 0.2 语法，显式使用 `py -m noesis` 可做旧版对照。

## 构建与复核

```powershell
. .\env.ps1
cargo build --locked --release --lib --bins
cargo test --locked --release -- --include-ignored
```

以下是可选的旧版验证、示例网页生成与查看器检查，分别使用 Python、Node.js 和 Windows PowerShell。

```powershell
py reproduce.py
py build_readable.py
node build_showcase.cjs
py -m unittest -v
py -m noesis.counters
py -m noesis.turing
node tests/replay.cjs
node tests/semantics.cjs
.\viewer\check-readable.ps1
```

本工作区的 Rust 工具链和依赖缓存在 .tools。载入 env.ps1 只影响当前进程。已缓存时可给 Cargo 添加 `--offline`，首次获取依赖需要联网，Cargo.lock 固定版本。重建示例会写入 examples、readable、showcase 下的二进制、图、报告或页面。修改 Rust 代码后请重新编译。

0.4 性能复测运行 `py -m benchmarks.precision.run` 和 `py -m benchmarks.precision.sustained`，在 `benchmarks/precision` 下另存结果。旧版性能记录见 [0.3 端到端测量](docs/NATIVE_SPEED.md) 和 [0.2 对照实验](docs/PERFORMANCE.md)。

## 命令行工具

```powershell
.\nsasm examples\06_factorial.nsa -o demo.nsb
.\nsverify demo.nsb
.\nsdump demo.nsb
.\nsgraph demo.nsb -o demo.svg
.\nsgraph demo.nsb --format dot -o demo.dot
.\nsrun demo.nsb --trace --stats
.\nsdebug demo.nsb --command "step 4" --command "state" --command "continue"
.\nsdump readable\matrix.nsp --explain
.\nsdebug readable\energy.ns --input 10 --command "step 5" --command source
10, 100, 150 | .\nsbatch readable\fibonacci.nsb --stats
```

nsverify 检查格式、引用和结构。nsdump 输出可再汇编的 NSA。nsgraph 默认生成 SVG，可选 DOT，未指定 -o 时写标准输出。调试器不指定 --command 时进入交互模式，支持 `step [N]`、`break ID`、`continue`、`state`、`list`、`save 文件`、`restore 文件`、`quit`。断点命令切换成员，continue 至少执行一步。检查点只保存原帧、输入和提交步数，恢复时用当前显式权限和预算确定性重放，消耗与步数成正比。保存用新文件名。检查点包含输入数据。

## 无文本构图

```python
from noesis import Graph, encode, decode
from noesis.machine import VM

# 数值记录为 (Opcode, 参数…)。入口 40，实际顺序 40→8→5→1
graph = Graph(40, {40:(7,0,8), 8:(1,0,5), 5:(8,0,1), 1:(0,)})
binary = encode(graph)
assert VM(decode(binary), [41]).run() == b"42\n"
```

[AI SDK 指南](docs/AI.md) 演示如何填充部分程序、合并独立生成的行、重写子图、增量传输、重定位和验证候选。宿主仅实现转移与工具，客体没有调用宿主代码的通道。

## 示例与证据

| 序号 | 覆盖内容 |
|---|---|
| 01–05 | 字节输出、加法、四则运算、分支、循环 |
| 06–10 | 阶乘、斐波那契、欧几里得算法、数组遍历、冒泡排序 |
| 11–15 | 链表、递归中序遍历、带环图广度优先遍历、矩阵乘法、大整数 |
| 16–20 | 递归、动态栈、运行时建图、二计数器表解释器、NOESIS 五指令子集解释器 |

每个编号有 .nsa、.nsb、.svg、.dot。[cases.json](examples/cases.json) 固定输入、权限和预期答案，[report.json](examples/report.json) 给出实际输出、统计与引擎核对情况，[traces.json](examples/traces.json) 保留回放数据。Rust 和 Python 比对每步的节点 ID、Opcode、后继和步号，并比对最终输出和资源统计。未声称比较了每个中间内存单元。额外的 [tape.nsb](examples/tape.nsb) 是只用三种节点的构造性证明见证，结果通过寄存器观察。

## 阅读路径

| 需要了解 | 入口 |
|---|---|
| 怎样写出可读的程序 | [新语义与原生编译](docs/NATIVE.md) · [示例及输出](showcase/report.json) |
| 哪些场景快于 Python | [0.5 乘除实测及 0.4 对照](benchmarks/precision/README.md) |
| 和 Rust、JavaScript、Python 相比如何 | [四种语言横向实测](benchmarks/cross/README.md) |
| 写同样的函数需要多少 Token | [六个函数和 17 个完整程序的分词实测](benchmarks/cross/TOKENS.zh-CN.md) |
| 为何采用这个计算模型 | [架构分析](ARCHITECTURE.md) · [决策记录](DECISIONS.md) |
| 如何写程序与解释错误 | [28 条指令和运行契约](SPEC.md) |
| 如何实现另一个加载器 | [位级格式、增量与专用词表](BINARY_FORMAT.md) |
| 数学定义和证明 | [形式语义](THEORY.md) · [图灵完备性](TURING_COMPLETENESS.md) |
| 现有模型真的能省词元吗 | [研究报告](RESEARCH.md) · [复现实验](benchmarks/README.md) |
| 继续开发 | [当前状态](PROJECT_STATE.md) · [路线图](ROADMAP.md) · [待办](TODO.md) · [接续步骤](NEXT_SESSION.md) |

实现集中在 [Rust 运行时](vm/lib.rs)、[二进制和图验证](noesis/core.py)、[参考解释器](noesis/machine.py)、[汇编与反汇编](noesis/asm.py)、[工具与调试器](noesis/cli.py)、[生成 SDK](noesis/sdk.py)、[可视化](noesis/visual.py)。共享不变式留在同一包中，避免为目录拆分复制逻辑。

**边界**　通用性定理针对无界资源的理想语义。原型固定 4096 位上限，单张图按一个活动标记执行。七种表示已有字节、分词和受控实验记录，真实模型生成与理解能力尚未验证。JIT、GPU/NPU、分布式、完整自托管和专用训练属于后续研究。
