# 复现实验

从项目根目录执行。解释器本身无第三方 Python 依赖。分词和 Wasm 对照需要可选依赖，第一次获取公开词表需要网络。当前 Windows 工作区已经配置项目本地的 .venv 和词表缓存。

```powershell
. .\env.ps1
.\.venv\Scripts\python.exe -m benchmarks.experiment
cargo run --release --locked --example throughput | Set-Content -Encoding utf8 benchmarks\rust.jsonl
```

新环境可先用 `py -m venv .venv` 和 `.\.venv\Scripts\python.exe -m pip install -r benchmarks\requirements.txt`。Linux 或 macOS 改用 `python3 -m venv .venv`、`.venv/bin/python`。C 需要 MSVC x64 或 cc。工程不会自动安装编译器。Windows 上 MSVC 通过 PATH 或 vswhere 检测，其他平台的流程尚未实测。进程间通信被环境禁用时，相应结果记空，详见 unavailable。要复测旧结果先保存 results.json 和 rust.jsonl，新运行会覆盖结果。

## 运行协议

1. corpus 内的 Python 和 C 是项目固定、可审阅的函数。Wasm 从同目录的 WAT 生成。NSA、NSB、图 JSON、NS-T1 由同一个图生成，在计时前检查往返。不要把模型产生的任意宿主语言文件放到语料目录运行。
2. 约定输入 x∈[0,20] 的整数，返回一个整数，无输出副作用。NOESIS 的返回口为 r1。枚举全部输入，检查 oracle。每批循环输入并核对结果累加。CPU 样本是给定驱动下的壁钟时间。
3. 每个引擎两个独立的 spawn 进程，各自先运行 21 个输入，计时不含编译。第一个进程独自测五批。随后两个进程同步接收命令完成三个批次。控制端记录总时间。峰值取第一个进程完成单进程采样时的历史最大工作集，包含驱动和运行时。Rust 微基准同进程对比两种初始化路径，统计口径不同。
4. raw 与 edited 分别实现末尾 +3 和 +4，计算字节编辑距离及传输通道上的 BPE 编辑距离。微基准不含写盘。生成器扰动实验保持同一批噪声提议，掩码拒绝后以真实字段兜底。成功恢复等于全图逐项相同。

## 真实模型采样协议

未运行模型实验。下列格式供未来接入，测试用合成日志已与正式结果分离。

- 用相同的任务说明、数值域、输出约定和查询预算。按模型版本、表示、任务、随机种子分层，每一轮先独立生成，再在同样的反馈和修复额度下继续。单独保留未见任务，避免演示语料泄漏。记录提示、采样参数、温度、工具、训练暴露、空输出和拒答。直接专用词表需要模型支持，Base64 需标明实际文本通道。
- 每行一个 JSON 对象，有字段 model、form、task、trial、attempts。form 取 python / c / wasm / nsa / nsb / graph / tokens。task 为 affine / series / fib。trial 为同组唯一整数。attempts 是按时间顺序排列的非空数组。模型标识需区分版本、通道和解码方法。
- 每次尝试的 completion_tokens 来自模型真实使用记录。NOESIS 各表示另提供 payload_b64，值是对应产物原始字节的标准 Base64，仅作日志封装。评分器限制体积、步数、位长、内存与输出，并禁止改图。其他语言由独立隔离的可信评分器提供 grader_id、布尔 syntax 和按 0…20 排列的 outputs，失败可提供空数组。本仓库不执行外部提交的宿主源代码。
- 命令 `py -m benchmarks.trials path\to\trials.jsonl`。输出按组给出首次结构通过率、首次全域通过率、修复后通过率、首次平均完成词元、修复成功数和这些修复的额外完成词元均值。均值只在修复成功样本上定义，必须同时看未解决比例。无记录时没有通过率。评分器不自行抽样、验证外部 grader 身份或核实模型计费。
- 独立理解实验应让模型回答节点作用、预测输出和最小反例，单列判断准确率。编码长度、通过率、延迟、训练代价和理解能力之间不预设因果关系。

结果解读及局限见 [RESEARCH.md](../RESEARCH.md)。
