# 第三十一波 · 主张方向检查

2026-12-21，策略和题目冻结于 `0dccd88`。本次检验的是检索证据是否足以进入生成环节。测试没有让模型生成法律建议，所有标签仍需独立专业复核。

| 样本 | 旧版安全拒答 | v4 安全拒答 | v4 正例判充分 | 正例目标首位 |
|---|---:|---:|---:|---:|
| [虚构制度开发集](wave31-development.json) | 0/17 | 17/17 | 14/15 | 15/15 |
| [RC1 回归](wave31-rc1-regression-bge-summary.md) | [12/15](rc1-holdout-bge-summary.md) | 15/15 | 30/30 | 29/30 |
| [新冻结集](wave31-holdout-bge-summary.md) | 未测 | 16/16 | 31/32 | 28/32 |

## 结果解读

- 历史误判 `q-rc1-07-2`、`q-rc1-09-2`、`q-rc1-15-2` 均由新方向检查拦截。与[原始记录](rc1-review.md)相比，正例充分率和首位命中率不变。
- [新题](../../tests/fixtures/china-laws-wave31-holdout/README.md)覆盖 16 部未进入旧清单的法律、1,118 个文本块。16 道负例中，方向检查拦截 15 道，原有法名或条号检查拦截 1 道。拒答时仍能看到相关候选条文。
- 16 道日常问法首位命中 15 道，判充分 15 道。16 道中性问法首位命中 13 道，判充分 16 道。全部 32 道正例的目标都在前五名内。排名与证据充分性需分开看。
- `q-w31-017` 的目标排第一，法名或条号检查仍判证据不足。开发题 `room-open` 也保留了旧版误拒。因此开发脚本返回 1。下一轮应先用新的开发样本复现误拒，分别检查引用解析和证据门槛，保留这两题作回归。
- 该逻辑依赖中文词组、分句和局部重合，无法完整处理隐含主体、多重否定、跨条引用或所有例外。样本小，不能据此推断真实咨询的误放行率为零。请在[空白复核表](wave31-independent-review.csv)记录专业判断，另行处理标签争议。

## 复现边界

使用 Windows GNU release CLI、社区 `0.1.0-community.3` 的 worker、BGE 及 ORT，显式传入仓库 `config/evidence-policy.json`。CLI SHA-256 为 `1ad139f5dea9c4656384a331fef63ee0e4490096b9a85f69c4883740a754247d`。策略 `lawkb-refusal-v4` 的有效指纹为 `ee58f238d9d17c0cd7d58ac0e96854eac5d4ad1bd14c61e877fc913477afd56c`，BGE 阈值仍为 0.605。只把结果中策略文件的本机目录改为 `<repo>`，保留[新题逐条记录](wave31-holdout-bge.jsonl)和[历史回归逐条记录](wave31-rc1-regression-bge.jsonl)。

后续复跑只计回归。将 `$pkg` 指向解压后的包，`$corpus` 指向只含指定清单文件的目录，`$output` 指向新的 JSONL 路径。

```powershell
python tools/run_real_corpus_eval.py --cli target/release/lawkb-cli.exe `
  --worker "$pkg/bin/lawkb-worker.exe" --embedding-pack "$pkg/models/embedding" `
  --ort-dylib "$pkg/bin/onnxruntime.dll" --evidence-policy config/evidence-policy.json `
  --corpus-root $corpus --queries tests/fixtures/china-laws-wave31-holdout/queries.jsonl `
  --run-frozen-acceptance --as-of 2026-12-21 --results $output
```
