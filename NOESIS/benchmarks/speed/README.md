# NOESIS 与 CPython 的预热调用对比

在 NOESIS 根目录运行。当前 Windows 工作区可先载入项目工具链。首次安装的机器需要 Rust、Python 3.10+ 和已缓存的 Cargo.lock 依赖。此实验不需要第三方 Python 包。

```powershell
. .\env.ps1
py -m benchmarks.speed.run
```

运行会重新编译 release 测量器并覆盖 [results.json](results.json)。只比较 Python 函数和 NOESIS 参考语义可用 `py -m benchmarks.speed.run --python-only --rounds 1`，不改结果文件。所有被测 CPython 函数固定在 [tasks.py](tasks.py)。[驱动](run.py) 只接受轮数和模式参数。

| 场景 | NOESIS 源码 | 每批依次重复的 32 组输入 |
|---|---|---|
| 仿射 | [affine](affine.ns) | −10000 到 10000 中取样 |
| 短求和 | [series](series.ns) | 0 到 31 的排列，求和后加 3 |
| 长求和 | [series](series.ns) | 512、573、…、2403 的排列，求和后加 3 |
| 平方和 | [squares](squares.ns) | 与长求和完全相同的输入 |
| 斐波那契 | [fib](fib.ns) | 0、1 和 3 到 90 的所有 3 的倍数 |
| 四维点积 | [dot](dot.ns) | 两个四维整数向量，分量 −100 到 100 |
| 订单满减 | [order](order.ns) | 三个价格 1 到 18，数量 0 到 5，满 100 减 20 |

## 计时边界

1. 每个场景用一份源码生成一个 NSB 图。先用 CPython 函数给出期望值，逐个核对 Python 参考机的输出与输入消耗、Rust 大整数机的输出与最终寄存器、Rust 快路径的返回值和两台 Rust 引擎的逻辑步数。固定种子 91037，保存所有输入、期望值及节点数。有限输入的一致不能证明任意输入等价。
2. 每个场景启动一个长驻 [Rust 测量器](runner.rs)，从相同的 NSB 解码创建 Machine 和 FastProgram。三条调用路径各热身一批，再按六种执行次序各测一批。两个进程不同时计时。Python 使用 perf_counter_ns，Rust 使用 Instant。计时区不包含进程启动、编译、解码、跨进程通信、写终端、校验和或答案核对。
3. Python 在预先构造好的输入列上运行 `list(map(fn, *columns))`，让内置 map 调用普通 Python 函数，求和采用内置 sum，平方和使用生成器，点积直接展开。快路径在 Rust 循环中传入整数切片，以可复用寄存器执行带溢出检查的 i64 运算。两边都计入向新容器收集单整数结果的成本。Python 收集对象引用，Rust 收集机器整数。驱动、装箱和函数调用差异对仿射等短函数尤其明显，实际应用中跨语言调用还需另计开销。
4. 大整数路径每次克隆预先构造的输入并重置 Machine。它执行原图的 OUT，包含 VM 内部十进制格式化。随后从 OUT 的源寄存器读取整数，避免反复解析文本。这条路径每批次数较少，仅作为不同执行路径的开销参考。快速路径若需回退，测试直接失败，不会用快路径统计掩盖回退。
5. 计时结束后逐个比较全部结果，并在两端对第 i 个答案乘 i 再累加，取模 2⁶⁴，i 从 1 起。每批的总耗时保存在 elapsed_ns，调用次数为 batch_calls。median_ns 是总耗时中位数除以每批次数。python_over_fast 是 CPython 中位耗时除以快路径中位耗时，大于 1 表示本场景 NVM 更快。

这些程序的运行状态可放进有符号 64 位整数，未测超宽整数、动态改图、内存密集任务、逐次启动命令行、Python 数值扩展库或其他解释器。输出反映给定机器上的预热批调用成本，不能概括语言的整体性能。
