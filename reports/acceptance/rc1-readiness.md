# LawKB v0.1.0-rc.1 发布准备记录

2026-12-21 · **暂缓公开发布**。本轮使用内部测试包，未创建 RC 标签或 GitHub Release。

## 放行前的工作

| 项目 | 已有证据 | 尚需完成 |
|---|---|---|
| 证据判断 | [冻结集结果](../eval/rc1-holdout-bge-summary.md)中 30 道正例全部在前三位命中，15 道负例仅 12 道触发拒答 | 用独立开发样本修复对反向主张的误判。保留已观察数据作回归，另取新样本复验 |
| 专业复核 | [45 题空白表](../eval/rc1-independent-review.csv)和[争议复核单](../eval/rc1-review.md)已备好 | 由法律专业人员核对条文版本、证据方向和标签并签署结论，尚未外发 |
| 资源再分发 | [来源与声明](rc1-resource-licenses.md)已核对，三个便携包均包含完整补充声明 | 确认模型转换、分词器归属和适用第三方条款，记录审批人、范围与结论 |
| 发布 | [发布说明草案](../../docs/release-notes-v0.1.0-rc.1.md)已备好 | 阻断项解决后再冻结版本、复核最终包和 SBOM。内部测试包不得改名替代 RC |

## 同一提交的三平台验证

提交 `76b314fd88f4ef0df434a26a4e25757691d71b83` 的[内部构建](https://github.com/randyou/lawkb/actions/runs/50749678757)生成 `0.1.0-community.5`。随后[性能工作流](https://github.com/randyou/lawkb/actions/runs/50760923304)验证来源仓库、工作流、提交、外层和内层摘要、随包声明与包清单。三个系统使用相同的 512 维 BGE 指纹。[原始采样及包摘要](rc1-hosted-profile.json)含精确版本和运行环境。

| 托管环境 | 首次打开窗口 ms | CLI p50 / p95 ms | CLI 峰值 RSS MiB | 桌面峰值 RSS MiB | 窗口打开后观察秒数 |
|---|---:|---:|---:|---:|---:|
| Windows x64 | 1240.69 | 506.82 / 605.43 | 239.98 | 50.84 | 120.50 |
| macOS arm64 | 1943.98 | 810.34 / 1070.71 | 347.11 | 82.83 | 120.48 |
| Linux x86_64 | 1960.30 | 396.02 / 768.72 | 285.89 | 213.59 | 120.24 |

每个平台对同一个五块索引执行 51 次相同查询，首位均含目标片段和向量匹配。分位数取后 50 次，每次新启动 CLI 和 worker。RSS 为进程树采样峰值，可能重复计算共享页。各 runner 硬件不同，Linux 采用 Xvfb 和软件渲染。测试未测量 GUI 内的搜索延迟、完整大库、长期内存增长或物理显卡兼容性。另有[本机 Windows 记录](windows-community.3-performance.md)。

## 回滚和材料归档

- [Windows 回滚演练](windows-rollback-community.2-to-community.3.md)验证从 .2 哈希版升级到 .3 BGE 版后，可以从原备份恢复旧版检索。五条记录和源文件摘要保持一致，损坏备份与覆盖恢复均被拒绝。范围为相同 SQLite schema 4，不含跨 schema 降级或后续编辑合并。
- `community.5` 的 CycloneDX 清单覆盖 650 个 Cargo 组件，SHA-256 为 `afc6b5703a0d10c66fdac30a86570b6975df49c1a785086578e005489f3bcad0`。下载后通过本机锁定依赖图重建核对。
- 使用 `python tools/generate_sbom.py --project-version 0.1.0-rc.1 --output lawkb-0.1.0-rc.1.cdx.json` 生成的预备清单 SHA-256 为 `154bda6f3e5fe5c2b6bd6d71d622355a8fa22dc5a140648294c4822bd4cb688d`。复核时在相同命令后加 `--check`。若候选版本依赖有变化，须重新生成。模型与原生库单独核对。
