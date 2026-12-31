# AI 生成接口与认知边界

## 直接生成图

SDK 入口为 `noesis.core.Graph`，只需数值 ID、数值 Opcode、有序整数参数。下面的 Python 调用模拟已由生成器产生的整型字段。程序接收一个整数，加一并输出。跳转顺序是 40、8、5、1。整个过程没有汇编文本。

```python
from noesis import Graph, encode, decode
from noesis.machine import VM
from noesis.sdk import Draft, delta, apply_delta, features, compose, tokens, from_tokens

g = Graph(40, {40:(7,0,8), 8:(1,0,5), 5:(8,0,1), 1:(0,)})
raw = encode(g)
assert VM(decode(raw), [41]).run() == b"42\n"
assert from_tokens(tokens(g)) == g

# 一次事务在边上插入新节点，旧图不变
g2 = g.edit({8:(1,0,12), 12:(1,0,5)})
assert apply_delta(g, delta(g, g2)) == g2
assert VM(g2, [41]).run() == b"43\n"
assert g2.edit({8:(1,0,5)}, remove=[12]) == g

# 已声明图形状后，两个生成器可各自填写一部分
a = Draft(40,[40,8,5,1]).feed(40,7,0,8).feed(8,1,0)
assert 5 in a.domain(8) and 99 not in a.domain(8)
b = Draft(40,[40,8,5,1]).feed(5,8,0,1).feed(1,0)
assert a.feed(8,5).merge(b).finish() == g

# 选中出口，右图重编号后共享寄存器、内存、栈和输出
tail = Graph(0, {0:(1,0,1), 1:(8,0,2), 2:(0,)})
joined, mapping = compose(g, 1, tail)
assert VM(joined,[41]).run() == b"42\n43\n"
entry, node_rows, control, register_ports = features(joined)
```

`Graph` 完成时验证闭包，节点不可原地修改。`Draft` 可保留空行、部分参数和前向引用。`domain(i)` 给下一字段允许的整数范围或 ID 集。常量的范围极大，仅作成员关系测试，不应把整个范围物化。`feed` 逐项接收，首个不合法字段被拒绝，已接收的前缀保留。`merge` 要求声明相同且同一行的前缀相容。`finish` 拒绝未完成程序。`compose` 只重定位显式 e 字段，含反射操作的右图必须由调用者显式处理数值 ID。两图寄存器命名空间共享，调用者需要约定可写端口。

`features` 返回入口、[ID,op,a,b,c,d] 零填充行、[源 ID,参数位置,目标 ID] 控制三元组、[节点 ID,端口号,读写位] 寄存器三元组。读写位 0 为读，1 为写，INC 和 DEC 各有两条。无效列由签名掩码消去。返回值保留 Python 整数，大整数转浮点嵌入前应分块。该接口可以把构图和模型实现解耦。

## 面向生成的假设

| 目标 | 已落地的操作 | 不能由结构保证的性质 |
|---|---|---|
| 缩小上下文 | 去名字、固定端口签名、按 ID 增量 | 小程序帧头可能占主导，文本 BPE 可能更短 |
| 降低长距离依赖 | 先预测 ID 集，再分行预测 Opcode 和边 | 跨循环的数据不变量仍可能跨越整图 |
| 定位和修复 | 指向节点、槽位或载荷偏移，保留图版本 | 合法操作之间也有逻辑错误 |
| 并行与补全 | Draft 前缀、相容合并、一次闭包检查 | 冲突需要调用者决定哪条记录可信 |
| 专用 Token | NS-T1 的单词元 Opcode、寄存器、分块整数 | 专用位置数不能换算成通用模型成功率 |
| 神经网络直接输出 | 可按节点分类、按边做指针选择、常量按块生成 | 未训练专用生成器，实际泛化未知 |

序列化只是图的一种排列。对已有图保留稳定 ID 可减少修改扩散。对新图，随机编号造成等价排列过多，可研究入口优先的规范分配，但反射程序会观察编号，重命名前要检查可观察性。建模时可以把 Opcode 预测、端口角色约束和边候选掩码拆分。参考 [GraphRNN 的分阶段图生成](https://arxiv.org/abs/1802.08773) 和 [PICARD 的增量约束](https://arxiv.org/abs/2109.05093)。这些论文未评测 NOESIS。本项目的扰动实验只验证给定词元候选下的局部约束。过滤还可能改变抽样分布，参见 [Grammar-Aligned Decoding](https://arxiv.org/abs/2405.21047)。

## 可选认知层

[认知模块](../noesis/cognition.py) 为独立适配器。VM 不导入它。NVM 的 EQ 只比较精确整数；适配器的 similarity 返回 1/(1+L₁距离)，仅为整数向量距离示例，没有训练得到的语义模型。

- Tensor 持有正维度及行优先整数数组，可按索引读取。向量为一阶张量。未实现神经网络算子库。
- Prediction 把候选图、来源和有理数权重绑定。distribution 把正总质量归一化。权重未校准，不表示真实世界正确概率。Proposer 是调用者注入的候选生成接口，search 按权重稳定排序，用限额且默认无改图权的 VM 验证给定用例。没有隐式联网或模型调用。
- Observation 分 match、mismatch、trap、unknown。无判定依据为 unknown，运行异常为 trap。匹配仅确认该输入输出对。错误的高权重预测仍可能排在前面，不能绕开验证。
- Memory 分离预测关系和带证据索引的 Fact。已接纳的有向关系形成有限知识图谱。predict 只影响模糊成员度，合取取最小值，缺项返回未知。即便分值为 1，也不能自动写入事实。accept 是可信调用者显式接纳的边界，系统不会验证外部证据真伪。
- plan 对允许的动作和深度做有限广度优先搜索，返回最短证据路径，verify 检查起终点、动作、长度和每一步的证据成员。查不到只表示当前图和预算不足。支持有限可达性推理，不承担开放世界的通用规划。

```python
from fractions import Fraction
from noesis.cognition import Fact, Memory, Tensor, Prediction, assess
from noesis import Graph

assert Tensor((2,2),(2,3,5,7)).at(1,0) == 5
k = Memory()
k.predict(0,7,1,Fraction(1))
assert k.plan(0,1,{7},1) is None
k.accept(Fact(0,7,1,"experiment-01"))
route = k.plan(0,1,{7},1)
assert k.verify(route,0,1,{7},1)
p = Prediction(Graph(0,{0:(0,)}), Fraction(1,2), "local")
assert assess(p,[],None).status == "unknown"
assert assess(p,[],b"").status == "match"
```

生产接入时需要让外部服务只提交候选数据和来源。模型接收何种上下文、权重如何校准、谁能接纳证据、哪些行为能发布、预算和审计如何管理，都应作为独立部署策略。当前 NVM 无提升权限和调用宿主模型的指令。
