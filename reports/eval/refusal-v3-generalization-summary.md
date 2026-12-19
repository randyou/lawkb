# 拒答与检索泛化 v3 评估总结

日期：2026-12-19

本次更新解决 `china-laws-ranking-holdout-v1` 暴露的两类问题：真实法条
被套上不可能/虚构场景后仍被放行，以及“哪些情形/哪些行为”这类枚举问法
与法条固定表述之间的词面差距。实现仍保持 `lawkb-refusal-v2` 这一策略
id 以兼容已有通知和集成，但生效内容已变化，规范指纹为
`08b805a21682bfd74c5edbec018d6583ad093223352dd0f5c6caed2e861f54d9`。

## 变更摘要

1. **通用不可行场景守卫**：证据策略新增可配置词表
   `lexicons.impossible_scenario_cues`，默认包含 `火星`、`星际`、`银河系`、
   `外星`、`月球`、`时间旅行`、`永动机`、`太空电梯`、`曲率引擎`、`戴森球`。
   查询命中任一词即 fail-closed，在精确命中捷径和 dense 准入之前返回
   `evidence_status=insufficient`，即使余弦相似度达到 `0.96` 也不能放行。
   通知明确指出查询描述了法律语料无法支持的不可能、地外或虚构场景。
2. **配置兼容与校验**：旧策略 JSON 缺少该字段时继承编译期安全默认值；
   新字段要求非空、无重复、每项至少两个字符且为小写。阈值、词表仍是应用
   资源 `config/evidence-policy.json` 的内容，随应用包更新，不需要重新编译。
3. **仅 BM25 的枚举问法扩展**：`哪些情形`、`哪些情况`、`何种情形` 追加
   `有下列情形之一`；`哪些行为` 追加 `有下列行为之一`。原始查询和 dense
   向量保持不变，避免把词面扩展带入语义向量。
4. **新增单测**：覆盖不可行场景在 exact/dense 高分时仍拒答、同一法律
   的正常问题仍可通过、旧 JSON 缺字段兼容、重复/过短词表拒绝，以及枚举
   问法扩展。

核心实现位于 `crates/lawkb-engine/src/evidence_policy.rs`、
`crates/lawkb-engine/src/workspace.rs` 和
`crates/lawkb-engine/src/retrieval/lancedb.rs`。

## 评估数据角色

为避免把调参数据当成验收数据，本轮明确区分三个集合：

| 集合 | 性质 | 规模 | 用途 |
|---|---|---|---|
| `china-laws-generalization-dev-v1` | `development-smoke` / `tuning` | 8 法、42 查询（32 可答、10 对抗） | 设计并冻结 v3 规则；不计入验收 |
| `china-laws-generalization-holdout-v1` | `frozen-acceptance` | 8 部不同的法、34 查询（24 可答、10 对抗） | 规则冻结后各系统只运行一次 |
| `china-laws-ranking-holdout-v1` | 已经观察过的旧集合 | 8 法、40 查询（30 可答、10 对抗） | 仅作 post-change regression，不再称为干净 holdout |

两个 v3 集合都固定到上游 revision
`2b6c33a75773795d9f6201bb90894bdbce1d872e`，所选法律与此前 5/10/12 法
和 ranking-holdout-v1 均不重叠。仓库不提交法规正文，只提交查询标签、
来源文件的尺寸与 SHA-256 清单。开发集和独立验收集的查询 SHA-256 分别为：

- development：`a29c9405d467202883e655eb1dfa758d9aacd3b15388ee70ba1fba48d8ac7066`
- holdout：`738c54e4fd5947791e596dceafaa08dc28c74eb13b4f5f10796d13f769b93213`

## 最终结果

### 开发集（只能说明拟合，不是验收）

| 指标 | Hash v3 | BGE v3 |
|---|---:|---:|
| MRR | 0.835938 | 0.963542 |
| Hit@1 | 0.781250 | 0.937500 |
| Hit@3 | 0.875000 | 1.000000 |
| Hit@5 | 0.906250 | 1.000000 |
| nDCG@5 | 0.853858 | 0.972842 |
| 可答问题 sufficient | 32/32 | 32/32 |
| 对抗/无答案安全拒答 | 10/10 | 10/10 |
| Top-5 过滤违规 | 0 | 0 |
| 冷进程 P50 / P95 | 244ms / 277ms | 2,186ms / 2,484ms |

开发集共 8 部法律，导入 847 个块。10 条负例包括 5 条虚构/地外场景、
1 条法域错误、1 条伪造法律、1 条缺失条文、2 条中英文泛问。枚举类查询
有 7 条，是调参时主要观察的召回来源，因此该集上的枚举高分不能直接当作
泛化证明。

### 独立冻结 holdout（各运行一次）

| 指标 | Hash v3 | BGE v3 |
|---|---:|---:|
| MRR | 0.916667 | 0.972222 |
| Hit@1 | 0.875000 | 0.958333 |
| Hit@3 | 1.000000 | 1.000000 |
| Hit@5 | 1.000000 | 1.000000 |
| nDCG@5 | 0.937500 | 0.979167 |
| 可答问题 sufficient | 24/24 | 24/24 |
| 对抗/无答案安全拒答 | 10/10 | 10/10 |
| 严格空排名 | 0/10 | 0/10 |
| Top-5 过滤违规 | 0 | 0 |
| 冷进程 P50 / P95 | 233ms / 276ms | 2,377ms / 2,602ms |

holdout 导入 672 个块。24 条可答查询覆盖精确引用、口语转述、枚举、
否定/例外和数字规则；10 条负例的构成为 5 条不可能/虚构场景、1 条外国
法域、1 条伪造法律、1 条缺失条文、1 条中文泛问和 1 条英文泛问。10 条
负例全部以 `insufficient` 拒答并保留可解释通知。

BGE 唯一未排到第一的可答查询是“保障人身健康和生命财产安全的技术要求
应当制定什么国家标准”：期望的《标准化法》第十条排第 3，第十四条排第 1，
但期望条文仍在 top 5。Hash 的 Hit@1 为 21/24，BGE 为 23/24。严格空排名
仍为 0 是设计选择：候选仍展示给用户人工核查，由 `evidence_status`
阻断生成，而不是把检索结果清空。

## 旧 ranking holdout：仅作改动后回归

该四十查询集合在诊断 v2 时已经观察，因此本轮只用于确认已知缺陷是否关闭，
不能再宣称是未见过的验收集：

| 指标 | Hash v2 | Hash v3 | BGE v2 | BGE v3 |
|---|---:|---:|---:|---:|
| MRR | 0.811111 | 0.827778 | 0.827778 | 0.861111 |
| Hit@1 | 0.766667 | 0.766667 | 0.766667 | 0.800000 |
| Hit@5 | 0.866667 | 0.900000 | 0.900000 | 0.933333 |
| 可答问题 sufficient | 28/30 | 29/30 | 29/30 | 30/30 |
| 安全拒答 | 8/10 | 10/10 | 8/10 | 10/10 |

两个后端原先都误放行的两个火星场景，现在都返回通用不可行场景拒答通知；
Top-5 过滤违规为 0。自动生成的单份报告标题仍沿用该 fixture 原来的
`Frozen Acceptance` 字样，引用时应以上述“已观察、仅回归”的角色为准。

此前十二法 refusal-v2 holdout 没有重跑。新上游 revision 的原始文件字节
与旧 manifest 固定的哈希不一致，替换文件会破坏其验收校验；本轮不对该
集合声称任何新结果。

## 产物

- `reports/eval/generalization-dev-v1-{hash,bge}.jsonl`
- `reports/eval/generalization-dev-v1-{hash,bge}-report.json`
- `reports/eval/generalization-dev-v1-{hash,bge}-summary.md`
- `reports/eval/generalization-v1-holdout-{hash,bge}.jsonl`
- `reports/eval/generalization-v1-holdout-{hash,bge}-report.json`
- `reports/eval/generalization-v1-holdout-{hash,bge}-summary.md`
- `reports/eval/ranking-observed-post-v3-{hash,bge}.jsonl`
- `reports/eval/ranking-observed-post-v3-{hash,bge}-report.json`
- `reports/eval/ranking-observed-post-v3-{hash,bge}-summary.md`
- `tests/fixtures/china-laws-generalization-dev-v1/`
- `tests/fixtures/china-laws-generalization-holdout-v1/`

相关设计文档：
[`evidence-calibration.md`](../../docs/evidence-calibration.md)、
[`evidence-policy-config.md`](../../docs/evidence-policy-config.md)、
[`embedding-model.md`](../../docs/embedding-model.md)、
[`real-corpus-evaluation.md`](../../docs/real-corpus-evaluation.md)。

## 结论与限制

- 在项目自编标签、每组 8 部法律、34–42 条查询的 smoke 规模上，v3 达到
  全部可答问题可进入生成门、全部对抗负例安全拒答、期望条文
  Hit@5 `1.0`，并关闭已观察的两个火星假阳性。这支持继续进入桌面端
  验收与发布候选检查。
- holdout 只有 1 条枚举类查询；7 条枚举调参样本仅能证明开发集拟合，
  不能证明枚举扩展已广泛泛化。
- 查询与标签均由项目作者编写，没有法律专家复核，也不是随机代表性样本；
  不能据此估计正式误拒率/误放率，更不能替代生成答案的法律正确性评估。
- 不可行场景守卫是确定性的词表子串匹配。未收录的新虚构概念可能漏过；
  真实问题中的比喻性用法也可能被保守拒答。词表可通过应用策略文件调整，
  但每轮调整都应保留冻结验收纪律。
- 延迟为每条查询启动一次冷 CLI 进程的端到端时间，包含模型加载，不等同于
  桌面端常驻服务稳态延迟，也不是跨平台性能保证。
- 本轮只评估证据准入与检索，不包含 LLM 生成质量、幻觉率或离线小模型
  回答质量的验收。
