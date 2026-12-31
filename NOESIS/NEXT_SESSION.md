# 接续开发

0.5 优先阅读[求和优化](docs/CLOSED_SUMS.md)和[大整数复测](benchmarks/precision/README.md)。使用 `py -m benchmarks.precision.recheck` 对照当前编译器与 CPython。历史测试保留在下文。

## 0.4 开发记录

当前是 0.4。阅读[数学语义](docs/MATH.md)、[实测](benchmarks/precision/README.md) 和 [TODO](TODO.md)。示例优先使用可读的英文标识符与数学表达。高精度测试的最终样本是 `benchmarks/precision/release.json` 和 `sustained-release.json`。复测使用 `py -m benchmarks.precision.run` 及 `py -m benchmarks.precision.sustained`，指定未占用的输出名以保留历史。`showcase/*.ns` 和 `showcase/cases.json` 定义原生语义样例与独立预期。不要只改派生的二进制、网页或报告。

进入 NOESIS 后运行 `. .\env.ps1`、`cargo build --release --locked --offline --lib --bins`、`cargo test --release --locked --offline -- --include-ignored`。全新机器首次构建去掉 `--offline`。改动编译器后运行 `node build_showcase.cjs`、`node tests/semantics.cjs` 和 `.\viewer\check-readable.ps1`。已分发的独立 exe 需要用 `nsc native` 输出到新文件后复核和更新。用 `py -m benchmarks.native_timing` 刷新端到端比较。下文为 0.2 与核心层的补充检查，旧 Python 解析器不接受新语法。

Rust 快路径的回退、输入预算、循环融合、改图发布及大整数故障需要同时测试。先构建 release，再运行下面的检查。要刷新两组速度测量，可在没有其他高负载任务时运行 `py -m benchmarks.speed.run` 和 `py -m benchmarks.command_timing`，更新性能报告，保留环境和不利结果。

1. 从仓库根目录进入 NOESIS。先读 README、PROJECT_STATE 和 TODO。用 git status 确认当前工作树，保留用户改动。
2. 本机 PowerShell 运行 `. .\env.ps1`，然后执行 `cargo build --locked --offline --release`、`cargo test --locked --offline`、`py -m unittest -v`。新机器首次构建去掉 --offline。回放逻辑可用 `node tests/replay.cjs` 检查。
3. 改指令时保留已有数值编号，检查 noesis/isa.tsv、SPEC、Python 转移、Rust 转移、写集合、SDK 角色、调试投影、格式版本和黄金向量。新语义要显式演进版本。两台引擎共用字段表，各自实现转移。
4. 预期输出在 examples/cases.json，源图在 examples/*.nsa。运行 `py reproduce.py` 生成新产物并逐步比对，再运行测试。不要让实际输出自动改写预期答案。`examples/tape.nsa` 由 noesis/turing.py 生成。
5. 复测性能前保留 benchmarks/results.json 和 rust.jsonl 的原始快照，参阅 benchmarks/README.md。实验数据变化时同步修订 RESEARCH。缺测保持未验证。
6. 先处理源码启动和长整数瓶颈，补浏览器与跨平台回归。随后做更大规模、未见任务的结构生成实验。若暂无外部模型，优先开发隔离评分与反例集，保留模型成绩空值。
