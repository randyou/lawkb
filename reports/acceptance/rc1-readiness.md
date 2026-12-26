# LawKB v0.1.0-rc.1 发布准备记录

2026-12-27 · **暂缓公开发布**。本轮使用内部测试包，未创建 RC 标签或 GitHub Release。

后续进展见 [v0.1.0 发行清单](v0.1.0-readiness.md)。RC 升级、恢复和回滚已补验。以下为 RC 阶段记录。

## 放行前的工作

| 项目 | 已有证据 | 尚需完成 |
|---|---|---|
| 证据判断 | [第四十四波](../eval/wave44-refusal.md)在 Windows 本地通过旧题 453/453 与新题 30/30，191 道反例全部拒答，292 道正例全部首位命中 | 三平台实包只做小样本检查，未重复完整 483 题。项目自编题目的通过率不能替代独立法律评审 |
| 专业复核 | [483 题盲审表](../eval/rc1-review-483.csv)、[材料清单](../eval/rc1-review-sources.json)和[填写说明](../eval/rc1-review-guide.md)已备好 | 由法律专业人员核对条文版本、证据方向和标签并签署结论，尚未外发 |
| 资源再分发 | [community.7 专项核验](rc1-license-audit.md)已通过三平台便携包下载复验 | [项目决定](rc1-license-decisions.csv)为 BGE 同意、四项附条件同意。[条件复核](rc1-conditions.md)后仍需裁定 ONNX 来源证据和 ORT 静态组件范围 |
| 发布 | [发布说明草案](../../docs/release-notes-v0.1.0-rc.1.md)已备好 | [内部 RC 和 SBOM](rc1-attachment-review.md)已验。若重建或发布须复核实际分发字节 |

## 0.1.0-rc.1 内部候选

提交 `08984c9` 的三平台原生桌面、核心 CI、打包烟测、候选构建和下载实测均通过。[附件复核](rc1-attachment-review.md)记录完整摘要和警告。资源签署、独立法律评审和公开放行仍待完成。

## 0.1.0-community.7 许可材料验收

提交 `f3c7f06` 的[三平台包](rc1-community7-profile.json)已验证模型、运行库和完整许可文本。决定范围和未闭合条件见[专项报告](rc1-license-audit.md)。独立桌面 CI 的 macOS 作业未获机器，已在上述 RC 提交补验。旧版安装和回滚记录仅覆盖下述原版本。

## 0.1.0-community.6 内部验收

提交 `5a56ce7a18d68fc38515fdf6e10ac0ef2be1bc32` 的[核心 CI](https://github.com/randyou/lawkb/actions/runs/51249196426)、[原生桌面](https://github.com/randyou/lawkb/actions/runs/51249196543)、[打包烟测](https://github.com/randyou/lawkb/actions/runs/51249196521)、[社区构建](https://github.com/randyou/lawkb/actions/runs/51249294055)和[实包验收](https://github.com/randyou/lawkb/actions/runs/51258759418)全部成功。核心 CI 中 macOS 两次未分配到托管机器，原运行重试后通过。

| 环境 | 打开窗口 ms | CLI P50 / P95 ms | 桌面峰值 RSS MiB | 首位检查通过次数 |
| --- | ---: | ---: | ---: | ---: |
| Windows x64 | 1884.97 | 381.37 / 456.46 | 50.97 | 51 |
| macOS arm64 | 1809.23 | 855.76 / 1165.34 | 82.94 | 51 |
| Linux x86_64 | 553.15 | 344.67 / 371.48 | 213.14 | 51 |

[来源、校验值与实测数据](rc1-community6-profile.json)已按来源 run、提交、BGE/ORT 声明和模型指纹核对。每个平台只索引 5 项、桌面采样约 120 秒。小样本结果不覆盖大库性能、长期运行、全新机器和跨版本恢复。随包声明核验通过不代表再分发审批完成。

首轮盲审只提供上述表格、材料清单及说明，内部保留[编号映射](../eval/rc1-review-key.csv)。原 45 题表继续作为历史记录，勿覆盖独立意见。

## community.6 实包清单与离线验证

[三平台离线演练](rc1-offline.md)已通过。各平台的[候选清单](../../release/community.6/)逐项记录已交付文件。原始包内清单保持不变。独立清单严格结构校验各剩一项相同的模型包再分发审批，未签署审批。RC 冻结时仍须按实际工件复验。

## 开发清单历史基线

引擎基线 `7a67aac`，评测归档 `45c2bcf`。格式、依赖方向、开发清单和 Cargo SBOM 校验通过。开发清单执行严格发布校验返回 10 项错误，分为以下三组。

- CLI、桌面端、worker、证据策略、嵌入式 llama 运行库和语义模型包仍只标记源码已核验。需以最终包中实际内容为准，核对路径、大小和 SHA-256。
- Linux x86_64 和 macOS arm64 在清单中仍待验证。旧版托管运行仅作历史证据。
- Linux/macOS 发布验证和生产模型包两项输入尚未关闭。需记录离线安装、回滚及再分发复核结果，不得直接修改状态绕过校验。

公开 RC 前应核对同一候选提交的 CI、内部构建及包实测，完成独立标签与再分发复核，归档候选清单和随包材料。标签发布后再核验实际下载附件。历史测试包不能替代最终附件。

## 历史内部包的三平台验证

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
