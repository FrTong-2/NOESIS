# NOESIS 0.5 项目状态

本地已验证 Windows x64。0.5 新增了[多项式求和识别与等价变换](docs/CLOSED_SUMS.md)、精确大整数的分组十进制转换以及带符号的乘除优化。新图仍为 NSB 1.0，旧版归档按原图运行。见[实测](benchmarks/precision/README.md)、[贡献说明](CONTRIBUTING.md)与[中文指南](README.md)。

本机通过 88 项 Rust 测试和 61 项 Python 测试。17 个当前示例和 20 个历史示例通过归档复核，离线脚本验证 713 个节点映射和 2,375 个回放位置。GitHub Actions 与 Ubuntu 构建尚待实际运行。

## 0.4 历史记录

先读[数学语义和优化](docs/MATH.md)、[可运行英文示例](showcase/index.html)、[精确整数性能报告](benchmarks/precision/README.md)。Windows x64 编译器、批处理和独立机器码都接入了宽整数执行器。NSB 1.0 格式保持不变。

- `vm/compiler/math.rs` 与 `diff.rs` 实现整数幂、矩阵幂、行列式、外积、迹、平方和、霍纳法与精确前向求导。`lower.rs` 和 `reduction.rs` 识别循环不变量，`--no-opt` 可生成对照图。
- `vm/wide.rs` 处理精确整数路径。循环融合保留逻辑预算，128 位前缀可提升到 4096 位范围内的大整数。`--slow` 保留参考执行。`tests/wide_exact.rs` 额外覆盖 857 次对照。
- 本机实测通过 82 项 Rust 测试（含真实机器码链接）及 61 项 Python 历史回归。16 个新系列程序和 20 个旧例均校验源码、归档、图、优化前后输出，共检查 653 个节点映射和 2,375 个旧版回放位置。已检查查看器解码与导出，浏览器与窗口的实际绘制未验收。
- 发布版长批次共 117,760 行。五组递推、乘积和整除循环快于 CPython 同算法写法。直接大整数乘除长批次略慢，`math.factorial` 和 `math.comb` 更快。实测与旧版记录分开保留。

## 0.3 历史记录

当前入口为 [原生工具与语义](docs/NATIVE.md)、[执行与构建成本](docs/NATIVE_SPEED.md) 和 [英文源码示例](showcase/index.html)。Windows 的编译、运行、归档、批处理、图导出与调试全部使用原生工具。Python 参考实现停留在 0.2。

| 能力 | 可检查产物 |
|---|---|
| Rust 语法树、语义与寄存器分配 | `vm/compiler/{syntax,semantic,reduction,lower}.rs` |
| 记录、管道、带过滤的归约、短路 | `showcase/*.ns`、`tests/compiler.rs` |
| 独立构建、格式、检查、画图、调试 | `vm/{nsc,formats,toolchain,inspect,debug}.rs` |
| 可选机器码后端 | `vm/aot.rs`、`tests/aot.rs`、`showcase/{fib,squares,stats}.exe` |
| 可复测性能 | `benchmarks/native_timing.py`、`benchmarks/native_results.json` |

Windows x64 已验证 59 个 Rust 测试（含两项实际机器码链接测试），另有 61 个 Python 历史回归。20 份高层旧例编译的 NSB 与 0.2 逐字节一致。9 个新例与 20 个旧例的源文件、归档和图均由原生工具执行并核对输出。离线页面脚本校验了 539 个节点映射，查看器导出核对了 29 组文件。尚未实测浏览器与 Windows 查看器的图形布局、其他操作系统、真实模型对代码的理解表现。

机器码生成依赖本机 Rust 编译器与匹配的编译库，输出独立运行。超出 64 位会转到完整 NVM，批量大整数样例仍慢于 CPython。详见 [后续工作](TODO.md)。

## 0.2 历史记录

当前主线为可读逻辑、完整表达、实际计算速度。请先读[语言指南](docs/READABLE.md)和[性能报告](docs/PERFORMANCE.md)。旧 NSB 1.0 与内核指令保持兼容。

| 能力 | 检查入口 |
|---|---|
| 函数、区间、归约、状态更新和向量矩阵 | `noesis/syntax.py`、`semantic.py`、`lower.py`、`readable/*.ns` |
| 无损源码归档、节点来源、查看器 | `noesis/bundle.py`、`cli.py`、`viewer/Readable.cs`、`nsread.exe`、`docs/NSP.md` |
| 执行与批量调用 | `vm/fast.rs`、`lib.rs`、`batch.rs`、`nsrun.cmd`、`nsbatch.cmd` |
| 20 个高层与 20 个底层例子 | `build_readable.py`、`reproduce.py`、`readable/index.html`、`examples/index.html` |
| 速度对照 | `benchmarks/speed/results.json`、`benchmarks/command_results.json` |

Windows x64 已通过 61 个 Python 测试、15 个 Rust 测试、314 个源码与节点映射、2,375 个回放位置。查看器解码与导出脚本核对了 20 组新文件和 24 个已有 NSB。检查覆盖页面数据和脚本逻辑，未做浏览器渲染验收。实测预热整数路径快于 CPython，源码启动和长批次大整数仍慢。未声称所有程序均更快或由此推导真实模型的理解能力。

Windows 压缩包额外包含 `target/release/nsrun.exe`、`target/release/nsbatch.exe` 和查看器，开发工具链与缓存不在其中。编译源码和 Python 工具需 Python 3.10+，已有二进制可以独立执行。

## 0.1 基线记录

工作目录为 NOESIS。源码、示例和测试均在本地。无外部模型密钥、远程部署或系统 PATH 修改。项目本地 .tools、.venv、target、.bench-build 为可重建的开发环境或构建产物，源码包不包含这些目录。

| 阶段 | 可检查产物 | 当前结论 |
|---|---|---|
| 1 理论 | ARCHITECTURE、THEORY、DECISIONS | 九类模型，四个候选，采用显式后继状态图 |
| 2 最小内核 | noesis/counters.py、turing.py、TURING_COMPLETENESS | 三节点充分，已实现带机到三个再到两个计数器的编译 |
| 3 二进制 | BINARY_FORMAT、noesis/core.py、vm/lib.rs | 两套解码器、规范化编码、CRC、差量与拒绝测试 |
| 4 工具 | vm、noesis、根目录六个命令、examples | 20 个示例双引擎验证，额外带机见证，离线轨迹与 SVG |
| 5 生成 | noesis/sdk.py、cognition.py、docs/AI.md | 局部掩码、相容合并、专用词元、张量与有限推理接口 |
| 6 验证 | tests、benchmarks/results.json、RESEARCH | 三个函数，七种表示，测量真实分词和驱动路径，缺少模型试验 |
| 7 优化 | Machine::restart、benchmarks/rust.jsonl | 实测降低静态图重复初始化成本，动态改图后禁用复用 |

已在 Windows x64 运行。31 个 Python 测试、5 个 Rust 测试以及 20 个例子的 2,375 个回放位置有自动检查。图灵机编译见证独立于这 20 例。20 个控制轨迹逐步一致，预期输出及资源统计通过。浏览器拒绝 file 协议的自动化访问，页面渲染与点击尚未实测。回放脚本语法、步进函数、数据行匹配和 SVG XML 由本地工具核验。未做其他操作系统实测、真实模型生成对照和形式证明助理认证。

详见 [下一会话](NEXT_SESSION.md) 与 [待办](TODO.md)。代码改动后应先重新构建 release，再重新生成派生文件，避免使用旧版 nsrun.exe。
