# LawKB v0.1.0 社区版发布说明

本版提供本地法律材料检索和引用核对工具。材料由使用者导入，结果需要人工核实。

## 选择下载文件

| 平台 | 下载文件 |
|---|---|
| Windows x64 | [便携 ZIP](https://github.com/randyou/lawkb/releases/download/v0.1.0/lawkb-v0.1.0-windows-x64.zip) |
| macOS Apple 芯片 | [DMG](https://github.com/randyou/lawkb/releases/download/v0.1.0/lawkb-v0.1.0-macos-arm64.dmg) 或 [便携包](https://github.com/randyou/lawkb/releases/download/v0.1.0/lawkb-v0.1.0-macos-arm64.tar.gz) |
| Linux x86_64 | [Debian 安装包](https://github.com/randyou/lawkb/releases/download/v0.1.0/lawkb_0.1.0_amd64.deb) 或 [便携包](https://github.com/randyou/lawkb/releases/download/v0.1.0/lawkb-v0.1.0-linux-x86_64.tar.gz) |

下载后，请用同名 `.sha256` 文件核对摘要。Linux 社区签名公钥指纹为 `9848 F44B 4845 6D3B F883 4163 F87C BA27 B6DC 741F`。系统可能对未签名、自签名或未公证的文件显示安全提示。

## 本次变化

- Windows x64、macOS arm64 和 Linux x86_64 的社区包使用同一版 BGE-small-zh-v1.5 和 ONNX Runtime 1.31.0 CPU。解压后保留完整目录，避免单独移动可执行文件。
- 默认在本地为导入材料建立 512 维索引。检索可以结合关键词、向量相似度、法条编号和适用范围过滤。程序不附带完整法规库，检索范围取决于导入的材料和元数据。
- Windows 提供未签名便携 ZIP。macOS 应用及 DMG 采用社区自签名，未公证。Linux 提供压缩包、Debian 安装包及分离签名。请按[社区发行说明](community-release-policy.md)核对来源与摘要。

## 从旧版升级

1. 停止写入，使用旧版创建备份，保留旧程序、原工作区和原始备份。
2. 在新目录用新版恢复备份并重建索引。旧版哈希索引与 BGE 索引不能互换。
3. 对照原始材料检查条文内容、来源和检索结果。回滚时另存升级后的工作区，用旧版将升级前的备份恢复到空目录并重建索引。升级后的新增数据需要单独核对。

[三平台离线演练](../reports/acceptance/v0.1.0-readiness.md)覆盖 community.7 升级到 RC.1、RC.1 升级到 0.1.0 和各自的备份恢复与回滚。数据库结构版本均为 4。跨结构降级和升级后增量合并尚未验证。

## 已知限制

- [第四十四波本地评测](../reports/eval/wave44-refusal.md)中，Windows 测试环境的 292 道正例均将目标条文排在首位，191 道反例均触发拒答。拒答时仍可能展示相关候选。使用时请核对条文版本、适用时间、主体、条件及例外。
- [自动复核](../reports/eval/v0.1.0-auto-review.md)发现一道题存在歧义，另有一道题需要限定搜索结果场景。上述评测使用项目自编标签，衡量检索和证据判断，未验证生成建议的法律准确性。请勿仅凭相似度或“证据充分”作出法律决定。
- 短时运行测试未覆盖长期内存增长、所有物理显卡和全新系统。复杂扫描件 OCR、自动更新和内置本地大模型不属于本轮验收范围。

## 发布材料

发行流程生成带版本号的 CycloneDX 清单及 SHA-256。该清单覆盖 Cargo 锁定依赖，模型和原生运行库另见包内 `THIRD_PARTY_NOTICES.md` 及[许可核对记录](../reports/acceptance/rc1-conditions.md)。自签名无法独立确认发布者身份。
