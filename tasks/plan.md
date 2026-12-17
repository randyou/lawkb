# Implementation Plan: Minimal Offline Legal Knowledge Base v0.1

Source spec: [最小个人法律知识库架构设计 v0.2](../docs/architecture/minimal-hybrid-kb-design.md)  
Detailed task list: [tasks/todo.md](todo.md)

## Overview

交付一个本地单用户产品：GPUI Kit 桌面端和 Rust CLI 共用 `lawkb-engine`，以 SQLite 为权威存储、LanceDB Embedded 为可重建混合索引；BM25 与本地向量经 RRF 融合；生成模型可选且与检索解耦。v0.1 只支持本地文件导入。

这份计划不按“先写完整数据库、再写完整 UI”分层；每个里程碑必须交付一个可运行纵切片。多 agent 并行成立的条件不是文件互不接触，而是先冻结少量 contracts，再让各车道只改自己的实现和测试。

## Architecture Decisions

- 六个包：`lawkb-engine`、`lawkb-llm`、`lawkb-worker`、`lawkb-app`、`lawkb-desktop`、`lawkb-cli`。
- 桌面和 CLI 只依赖 `lawkb-app` 的深模块 interface，不直接接触 SQLite、LanceDB、worker 帧或模型供应商 DTO。
- 权威写入、代际构建和发布由工作区写锁串行化；读查询固定不可变索引代际。
- 解析、嵌入和本地生成在 `lawkb-worker`，GPUI 主进程不链接原生推理库。
- 远程生成与内嵌生成都不阻塞本地检索；生成只消费混合检索证据包。
- 首版无来源同步、账号、服务器、移动端、Agent 工具、查询改写和 cross-encoder。

## Feature Nodes

每个节点都是一个可独立集成的工作包。表中的“主车道”是写入责任，不限制其提交测试或文档。

| Node | Feature | 主要交付 | Depends | 主车道 |
|---|---|---|---|---|
| FND-01 | 工程骨架 | workspace、六个包、依赖方向检查、CI | — | Platform |
| FND-02 | Contract v1 | IDs、修订、任务、查询/命中/错误、事件与内存 fake | — | Platform |
| FND-03 | Schema v1 | SQLite 表、约束、迁移与仓储测试 | FND-02 | Authority |
| VAL-01 | 数据与评测集 | 真实小样、调参/验收划分、期望标签 | — | Retrieval |
| VAL-02 | LanceDB 技术验证 | FTS/向量/RRF、jieba、版本固定、跨句柄实验 | — | Retrieval |
| VAL-03 | 离线资源验证 | 嵌入模型、解析器、词典、哈希/许可/CPU 预算 | — | Ingest |
| AUTH-01 | 工作区与对象 | 锁、SHA-256 对象、原子写入、任务持久化 | FND-02 | Authority |
| AUTH-02 | 身份与版本 | work/version/source map、导入幂等、来源冲突 | FND-03、AUTH-01 | Authority |
| AUTH-03 | 笔记锚点 | note revision、legal-unit 锚、重解析与待复核 | FND-03 | Authority |
| AUTH-04 | 删除与回收 | 墓碑、权威引用查询、延迟 GC | AUTH-02、AUTH-03 | Authority |
| GEN-01 | 候选代际构建 | generation 记录、独立 staging、固定库修订 | FND-03、VAL-02 | Authority |
| GEN-02 | 发布与读取 | verified、唯一 active、显式 Lance 版本、确定排序输入 | GEN-01 | Authority |
| GEN-03 | 恢复协议 | 超时/中断/租约/退役代际回收与故障注入 | GEN-02 | Authority |
| BAK-01 | 备份恢复 | 权威快照、对象清单、暂存恢复、索引重建 | AUTH-04、GEN-02、GEN-03 | Authority |
| ING-01 | Worker 骨架 | 帧协议、主进程监督、超时、取消、崩溃重启 | FND-02 | Ingest |
| ING-02 | 解析与结构 | 解析器适配、法律父子块、来源与修正覆盖 | ING-01、VAL-03 | Ingest |
| ING-03 | 嵌入任务 | 固定模型资源、向量批次、模型指纹、取消 | ING-01、VAL-03 | Ingest |
| ING-04 | 导入纵切片 | 原文件落盘到任务/解析/嵌入建议的幂等流水线 | AUTH-02、ING-02、ING-03、GEN-01、RET-01 | Ingest |
| RET-01 | 索引代际适配 | 建表、FTS、向量、按代际打开与校验 | GEN-01、VAL-02 | Retrieval |
| RET-02 | 混合检索 | 两路召回、RRF、去重、稳定排序、explain | RET-01、ING-03 | Retrieval |
| RET-03 | 精确与时效 | 名称/条号规范化、歧义、as_of、效力过滤 | AUTH-02、RET-02 | Retrieval |
| RET-04 | 降级与模式 | 活动代际配置、lexical-only、指纹与不足原因 | RET-02 | Retrieval |
| EVA-01 | 评测工具 | 数据集加载、指标、指纹、BM25/dense/RRF 报告 | VAL-01 | Retrieval |
| EVA-02 | 检索验收 | 调参后只跑一次预留验收集并形成结论 | EVA-01、RET-02、RET-03 | Verification |
| APP-01 | 应用深模块 | 搜索/导入/笔记/任务/提问 interface 与 fake | FND-02 | Client |
| CLI-01 | CLI 基础 | init/import/status/show 与 JSON 输出 | APP-01 | CLI |
| CLI-02 | CLI 检索与维护 | search/explain/index/backup/restore | CLI-01、RET-02、RET-03、RET-04、BAK-01、MOD-03 | CLI |
| UI-01 | GPUI 外壳 | 工作区、导航、任务中心、设置，先用 fake | APP-01 | Desktop |
| UI-02 | 资料与检索界面 | 导入、搜索过滤、阅读、笔记、错误状态 | UI-01、APP-01、RET-02、AUTH-03 | Desktop |
| UI-03 | Worker/恢复界面 | 任务取消/重试、降级、待复核、索引重建 | UI-02、GEN-03 | Desktop |
| MOD-01 | 模型配置与同意 | profile、凭据引用、外发同意失效、CLI 策略 | APP-01 | Models |
| MOD-02 | HTTP 生成适配器 | OpenAI-compatible、SSE、mock、错误归一 | MOD-01 | Models |
| MOD-03 | 回答编排 | 证据包、不可信资料包装、流、成员绑定 | MOD-02、RET-02 | Models |
| UI-04 | 本地问答界面 | 模型选择、流式草稿、来源侧栏、隐私提示 | UI-02、MOD-03 | Desktop |
| EMB-01 | 可选内嵌模型 | worker 内 `embedded-llama`、模型包、硬件门 | ING-01、MOD-03 | Models |
| REL-01 | 离线发行 | 三平台构建、资源打包、许可清单、安装验证 | VAL-03、ING-03 | Release |
| REL-02 | 集成验收 | 跨进程、故障、隐私、性能和验收集总闸 | 全部核心节点 | Verification |
| REL-03 | 发行文档 | 用户流程、已知限制、恢复/重建/回退与发行说明 | REL-02 | Release |

## Dependency Graph

```mermaid
flowchart LR
  FND01[FND-01 工程骨架] --> FND02[FND-02 Contract v1]
  FND02 --> FND03[FND-03 Schema v1]
  FND02 --> APP01[APP-01 应用深模块]

  VAL02[VAL-02 LanceDB 验证] --> GEN01[GEN-01 候选代际]
  FND03 --> GEN01
  GEN01 --> GEN02[GEN-02 发布与读取] --> GEN03[GEN-03 恢复]

  FND02 --> ING01[ING-01 Worker 骨架]
  VAL03[VAL-03 离线资源] --> ING02[ING-02 解析结构]
  VAL03 --> ING03[ING-03 嵌入任务]
  ING01 --> ING02
  ING01 --> ING03

  FND03 --> AUTH02[AUTH-02 身份版本]
  FND03 --> AUTH03[AUTH-03 笔记锚点]
  AUTH02 --> AUTH04[AUTH-04 删除回收]
  AUTH03 --> AUTH04

  GEN01 --> RET01[RET-01 Lance 适配]
  RET01 --> RET02[RET-02 Hybrid/RRF]
  ING03 --> RET02
  RET02 --> RET03[RET-03 精确时效]
  RET02 --> EVA02[EVA-02 检索验收]
  VAL01[VAL-01 评测集] --> EVA01[EVA-01 评测工具] --> EVA02

  APP01 --> CLI01[CLI-01 基础]
  APP01 --> UI01[UI-01 GPUI 外壳]
  APP01 --> MOD01[MOD-01 配置与同意] --> MOD02[MOD-02 HTTP] --> MOD03[MOD-03 回答编排]
  ING01 --> EMB01[EMB-01 可选内嵌]
```

未在图中重复画出的任务依赖以 Feature Nodes 表的 `Depends` 为准。`AUTH-01`、`BAK-01`、`ING-04`、`CLI-02`、`UI-02/03/04`、`REL-01/02` 在集成阶段连接这些独立支路。

## Parallel Workstreams

### 推荐 5 个并发实现车道

| 车道 | 默认负责人 | 拥有范围 | 可单独交付 |
|---|---|---|---|
| Platform / Integration | Agent P | 根清单、公共类型、迁移顺序、合并、版本策略 | 骨架、contracts、集成发布 |
| Authority | Agent A | workspace、SQLite、身份版本、笔记、删除、代际、备份 | 权威库、恢复协议、BAK |
| Retrieval | Agent R | LanceDB、RRF、精确时效、评测工具 | 混合引擎、评测报告 |
| Ingest / Worker | Agent W | worker、解析、结构、嵌入、资源 | 可恢复解析/嵌入纵切片 |
| Client / Models | Agent C | app 使用、CLI、GPUI、HTTP 模型与隐私 | CLI、桌面、生成 beta |

当有 6 个车道时，把 Client / Models 拆为：

- Client Agent：`lawkb-app` 的交互用例、CLI、GPUI；
- Models Agent：`lawkb-llm`、同意策略、回答来源边界。

若再有 7 个车道，可只把桌面拆成“基础与资料视图”和“任务/问答视图”；不要按每个按钮再拆。写入仍以文件 owner 为准。

### 写入 owner

| 写范围 | 单一 owner | 其他车道如何协作 |
|---|---|---|
| 根 `Cargo.toml`、公共 contract、migration 编号表、依赖守卫、最终版本集成 | Platform | 提交扩展请求；不直接改共享行 |
| `lawkb-engine` 的 workspace/store/identity/generations 与迁移 SQL | Authority | Retrieval/Ingest 只依赖其公开内部 interface |
| `lawkb-engine` 的 retrieval、eval 与性能用例 | Retrieval | 通过 manifest/hit contract 与 Authority 对接 |
| `lawkb-worker`、`lawkb-engine` 的 ingest/worker_protocol | Ingest | 通过版本化帧与 App 对接，不写客户端代码 |
| `lawkb-app`、`lawkb-cli`、`lawkb-desktop` | Client（拆车道时为 Client + Desktop） | 通过 App/Contract 对接，不改 engine SQL |
| `lawkb-llm`、模型配置/同意与 Mock 测试 | Models（拆车道时） | 通过 App 编排调用，不读索引/数据库 |

任务若预计改动超过约五个生产文件，或标题中需要两个“并”才能说清，领取前由 Integrator 再拆小。

### 可并行的最大集合

- **M0**：Platform、AuthoritySchema、RetrievalSpike、IngestResourceSpike、EvaluationSet 五路并行。
- **M1**：Authority、Worker/Ingest、Retrieval、CLI、GPUI shell（fake）五路并行。
- **M2**：Authority/Recovery、Retrieval/Eval、Worker、Desktop 资料视图、Models adapter(mock) 五路并行。
- **M3**：Cross-process QA、Desktop 问答、Models/Privacy、Embedded spike、Offline packaging 五路并行。

### 必须串行的部分

- 根 `Cargo.toml`/workspace 依赖与公共类型变更；
- SQLite migration 编号和公共枚举变更；
- 索引代际状态机及发布指针变更；
- 一个里程碑的最终集成、全量测试和 tag；
- 对外 interface 的破坏性修改。

这些变更由 Platform/Integration 车道的单一 owner 合并。其他 agent 只能在自己的 worktree 增加迁移并在集成请求中说明顺序，不能各自改同一份根清单。

## Agent Coordination Protocol

1. **先交 contract，再写实现。** 每个并行包引用 `Contract v1` 的类型/错误/事件；不允许在 UI 或模型代码里复制一套类型。
2. **一个节点一份写说明。** 开工前写明 owner、输入、输出、目标文件、依赖节点和验证命令；未满足 `Ready` 条件不得开工。
3. **一个 agent 一个 worktree/分支。** 生产代码、测试和必要的最小文档一起提交；不顺手格式化其他车道文件。
4. **共享文件单 owner。** 根清单、migration registry、公共 `model` 类型由 Integrator 修改；其他 agent 提交 patch 建议或通过接口扩展，不直接改。
5. **接口只做深。** 每个节点把主要行为藏在自己的 module interface 后；不要给每个数据库表或 provider 暴露一层薄 API。
6. **合入前独立验证。** 至少由非作者 agent 跑该节点 focused tests；影响活动代际、删除、授权或外发同意的变更还需人工批准。
7. **先合底层，再合消费方。** contracts/schema/migrations 先进入集成分支；消费方随后 rebase/合并，禁止把各自临时类型带进主干。
8. **失败也交付证据。** Spike 不通过必须提交数据、环境和结论，触发范围回退；不能以“预计可行”默认通过。
9. **大任务不跨两个验收面。** 一个任务同时改身份、索引和 UI 时拆开；agent 每次只关闭一个 feature node。
10. **里程碑冻结。** 到达里程碑后先跑集成门槛和回归，再开启下一波；未关闭的高严重度缺陷不靠继续加 feature 追赶计划。

## Milestones and Roadmap

以下周数是 5 个实现车道的相对估算，从 M0 开工算起，不是承诺日期。嵌入模型性能、解析器验证和三平台签名会改变日期。

| Milestone | 相对窗口 | 并行目标 | 必须集成 | 退出条件 |
|---|---|---|---|---|
| **M0 设计可执行** | W0–W2 | Platform、AuthoritySchema、RetrievalSpike、ResourceSpike、EvalData | 骨架、Contract v1、Schema 草案、spike 报告、冻结小样 | Contract/迁移可运行；解析与嵌入资源有通过或明确降级结论；查询集划分冻结；不满足时返回调整范围 |
| **M1 权威库与检索骨架** | W2–W5 | Authority 主链、Ingest worker、Retrieval FTS adapter、CLI fake→real、GPUI shell fake | 原文件落盘、导入任务、身份/版本、候选代际、FTS-only 查询、CLI import/search/status | 重复导入幂等；删除无副作用；LanceDB 已提交/SQLite 未切换可恢复；CLI 可在无生成模型下运行 |
| **M2 混合检索与恢复** | W4–W8 | Authority 恢复/备份、Ingest 结构/嵌入、Retrieval Hybrid/Exact/Eval、CLI 完整、GPUI 资料视图 | FTS+向量、RRF、精确/时效过滤、笔记锚点、备份恢复、worker 取消、桌面资料流 | 活动代际一致；笔记重解析不丢；共享对象删除正确；断网构建/搜索；RRF 相对 BM25 达到事先约定门槛；CLI/桌面同序 |
| **M3 可恢复桌面 Alpha** | W6–W9 | Desktop tasks/recovery、Cross-process QA、Models 配置/HTTP mock、Eval 验收、Embedded spike | 完整 GPUI 资料/任务/错误/恢复、worker 监督、跨进程测试、模型配置但不外发 | worker 被杀可重试；桌面与 CLI 交替读写通过；降级和 pending 状态清晰；GPUI 中文输入/关键工作流过关 |
| **M4 可选生成 Beta** | W8–W11 | Models/Privacy、Desktop Q&A、Security QA、Offline packaging、Embedded experimental | OpenAI-compatible HTTP、同意/失效、流式回答、证据成员、来源面板、mock 与一个真实服务验证 | 无同意零外发；改端点需重同意；日志无密钥/正文；未知引用不展示；生成故障不影响 search；非回环明文 HTTP 拒绝 |
| **M5 v0.1 Release Candidate** | W10–W13 | Verification、Release、Authority/Fix、Desktop/Fix、Docs | 三平台安装/离线资源、迁移、备份恢复、故障注入、隐私与性能报告、已知限制 | 第 9 节验收全通过；全新离线机器首次运行；备份恢复副本可重建；无已知阻断或高严重度数据/安全缺陷 |
| **M6 可选本地生成发行** | 可与 M3–M5 并行，不设发布承诺 | Models/Embedded、Release、Security、Performance | `embedded-llama` worker、独立模型包、CPU/加速矩阵、许可证和失败恢复 | 独立发行包在目标硬件和平台通过；不通过则不随 v0.1 发布，不阻塞 M5 |

### Critical Path

`FND-01 → FND-02/FND-03 → GEN-01 → GEN-02 → RET-01 → RET-02 → RET-03 → REL-02`

权威代际协议和混合检索是最高风险、最长依赖链。UI 和 HTTP 模型可以在 fake/contracts 上较早推进，但不能用它们倒逼提前冻结错误的公共类型。

## Checkpoints

### Gate G0 — End of M0

- Contract v1 与 Schema 草案可编译，focused contract/migration tests 通过；
- LanceDB、解析器、嵌入资源三个 spike 有可重现报告；
- 评测样本来源和调参/验收划分已冻结；
- 若离线资源或解析不达标，已决定 `lexical-only` 或缩减格式。

### Gate G1 — End of M2

- M1 核心故障注入全部关闭；
- 真实小样完成离线混合检索；
- RRF 达到调参前约定门槛，过滤违规为零；
- GPUI 不是假数据 demo，至少资料浏览/搜索与真实 engine 相通。

### Gate G2 — End of M4

- 桌面和 CLI 核心流程达到功能完整；
- 生成同意、隐私、引用成员测试通过；
- 备份恢复、跨进程、worker 崩溃已回归；
- 未决问题只剩性能调优、打包和文档。

### Gate G3 — M5 Release

- 三平台离线发行验证、全量验收和许可清单完成；
- 所有 Blocker 有自动化测试，且结果归档；
- 已知限制进入用户文档，未通过的可选能力明确不发布。

## Definition of Ready

一个 feature node 可由另一个 agent 领取前，必须满足：

- 依赖节点已合并或已有稳定 fake；
- 输入/输出类型和错误属于 Contract v1；
- 目标文件范围与其他正在进行的写入不冲突；
- Acceptance Criteria 与 Verification 命令已写在 `todo.md`；
- 不需要修改根依赖或公共枚举；需要时必须先由 Integrator 落地。

## Definition of Done

- 验收标准逐项通过，focused tests 与相关回归通过；
- 不越过 crate 依赖方向和文件 owner；
- 新错误形态进入统一错误类型，不向用户泄露状态数据库/供应商细节；
- 涉及持久化、删除、代际、恢复、授权或外发的行为有失败路径测试；
- 新增依赖/模型/词典记录许可证、版本和离线资源影响；
- 文档只更新该节点拥有的说明，不批量改写其他车道材料；
- 集成者关闭对应 `todo.md` 项后才算完成。

## Risks and Mitigations

| Risk | Impact | Early signal | Mitigation |
|---|---|---|---|
| `docling.rs` 在中文法律 PDF/Windows 不稳定 | 阻止 M1/M2 | ResourceSpike 失败、worker OOM | 先保留原文并缩减格式；换解析器或 make OCR unsupported |
| 本地嵌入 CPU 太慢或不许可 | 不能默认 hybrid | 固定模型 CPU p95/许可不过 | 缩小模型/格式、量化或正式标 `lexical-only`，不隐瞒 |
| LanceDB 跨版本/跨句柄行为漂移 | 读旧索引或半套索引 | Spike/故障注入发现 | 锁精确版本、显式代际打开；失败则替换内部适配器 |
| 多 agent 同时改 schema/根清单 | 合并冲突和语义分叉 | 多分支出现不同迁移号 | 单 Integrator、先 contracts、worktree 与文件 owner |
| 生成层过早耦合检索 | 无密钥不能检索 | UI 先依赖 provider DTO | UI/CLI 只依赖 `lawkb-app`，Models 用 fake/mock 独立推进 |
| 桌面和 CLI 并发假设错误 | 脏读、删除复活 | 跨进程测试失败 | 写锁+显式代际+租约；不通过则不承诺并发写入 |
| 评测调参污染验收 | 虚假混合增益 | 用同一集合反复调参 | 调参/验收冻结划分，EVA-02 只运行预定次数并留痕 |
| 内嵌 llama.cpp 拖垮发布 | 延迟或崩溃 | 构建/内存 spike 失败 | EMB-01 独立车道和发行特性，不阻塞 M5 |

## Open Decisions Owned by Spikes

- 默认本地嵌入模型的最终名称、量化、后端和资源预算；
- 中文 LanceDB FTS 字段配置及法律词表是否进入 v0.1；
- `docling.rs` 是否进入默认包、哪些格式在 v0.1 可索引；
- 精确条号解析器的首批规范化语法与人工消歧覆盖范围；
- 三平台离线包里模型/词典的实际体积与签名方式。

这些是 M0 必须关闭的验证项，不是实现 agent 可临场决定的自由项。
