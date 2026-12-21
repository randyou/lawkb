# LawKB 开发经验

进度和未完成项见 [任务清单](../tasks/todo.md)。这里记录可重现的判断方法。经验变化时更新原条目，并链接测试或报告。

## 检索命中后仍要检查证据方向

**症状**：目标条文排名第一，问题却把禁止当成许可，或者把可选行为当成义务。

先读 `--json --explain` 的 `evidence_status` 和 `notices`，再对照候选的正文、主体、行为、对象、前提与例外。精确条号说明找到了位置，向量分数衡量话题相似度，两者都不能直接证明题设。将硬性拒答检查放在精确命中和语义分数提前返回之前。不要让标题、另一条命中或同条中的其他主体提供孤立的方向词。

改动后同时检查反向题、正向题和中性问法。例如把“学员能否调整顺序”与“哪条允许学员调整顺序”成对测试。对“没有权利”先匹配更长的否定短语，注意“所有权人”里的“有权”是名词片段。见[开发样本](../tests/fixtures/wave31-development/)和[引擎实现](../crates/lawkb-engine/src/workspace/claim_direction.rs)。

## 保护独立评测

1. 开发集用于排查问题。策略确定前，由独立人员准备留出集，锁定上游修订、文件摘要、问题与标签。首次评测前仅校验输入可用性。
2. 先检查语料目录和清单文件完全一致。多出的旧版文件也会让导入失败。记录失败原因并保留已有锁和结果，使用独立输出目录。不删除锁，不覆盖首轮结果。
3. 明确记录 CLI、worker、模型指纹、证据策略指纹和实际日期。比较同一语料时只改目标变量。历史集用于回归，每一批新题只能首次用于独立验收。
4. 分开报告正例首位命中、充分率和反例安全拒答率。拒答时允许显示候选。保留误拒、误放和有争议标签，交由专业人员复核。归档前检查日志中是否有绝对路径或私有内容。

见 [RC1 样本来源与导入记录](../tests/fixtures/china-laws-rc1-holdout/README.md) 和 [复核流程](../reports/eval/rc1-review.md)。

## 排查证据不足

- 引用检查误拒时，先查看提取到的完整法名。自然问句里的“法律适用”曾被拆成以“法律”结尾的法名。对照测试自然问句、包含同一词组的真实格式法名和相反主张。一次正确的拒答也可能由无关检查触发，修复后要检查拒答理由。
- 相关分数接近门槛时，先检查正文能否直接回答。连续三组匹配曾不足以确认楼层，尽管原文明示地点。支持楼层的补判要求正文肯定断言、同一主体和确切楼层。注意摘录截断或丢弃问号会让条件与疑问看起来像事实。
- 复测时保留修复前的二进制和相同输入。Windows 构建出现页文件或内存分配失败时，等其他 Cargo 进程结束，再用 `-j 1` 串行重试。多个子 Agent 使用同一构建目录时只指定一人执行构建。

## Windows 构建与运行

在 Windows GNU 环境中，合并构建 CLI 与启用 FastEmbed 的 worker 曾导致 Lance 编译内存不足。可按[发行工作流](../.github/workflows/community-release.yml)分步构建。资源紧张时降低 Cargo 并发，例如 `cargo build --locked --release -j 1 -p lawkb-cli`。确认每步退出码，避免误用上次生成的二进制文件。

对解压后的 ZIP 使用 `scripts/test-windows-portable-community.ps1 -RequireBge`，配合 `-ZipPath` 和 `-DiagnosticsDir`。检查独立配置下索引指纹、向量命中和备份恢复后的指纹。仅看文件存在或 hybrid 模式会漏掉哈希回退。桌面打开日志只证明启动成功。见[真实包回滚演练](../reports/acceptance/windows-rollback-community.2-to-community.3.md)。

## 发行复核

- 检查 YAML 中含冒号加空格的脚本命令。pip 的 `--only-binary=:all:` 曾导致单行 `run` 被解析成映射，改用 `run: |` 并先解析工作流。
- 同一版本的本机构建与托管包可能有不同摘要。保留提交、运行 ID、外层下载摘要、内层文件校验值。签名脚本成功后还要下载复验，曾有三份 Linux 分离签名因上传路径遗漏而丢失。见[问题记录](../reports/acceptance/community-release-0.1.0-community.1.md)及[修复验证](../reports/acceptance/community-release-0.1.0-community.2.md)。
- 先运行 `community-release.yml`，再在同一提交上把成功运行的 ID 传给 `rc-profile.yml`。CLI 每次创建新进程的耗时不能替代常驻 worker 或 GUI 搜索延迟。见[测量范围](../reports/acceptance/rc1-readiness.md)。
- Cargo SBOM、模型与运行库声明、再分发审批分别记录。核验包内声明只证明文件已交付，外部审批结论仍需审查人确认。
