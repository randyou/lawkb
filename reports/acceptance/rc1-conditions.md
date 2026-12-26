# RC 资源再分发条件复核

核验对象为提交 `08984c99561f784854bc521b9ac7913712ae11e1` 的固定资源。2026-12-27 复核。原[项目决定](rc1-license-decisions.csv)针对 community.7，只有摘要一致的输入沿用核查证据。公开许可允许在适用范围内按条款办理，无须将每次分发都作为新的授权申请。以下结论不替代项目签署。

## 逐项结论

| 对象 | 可以直接落实 | 仍需判断的边界 |
|---|---|---|
| ONNX | [BAAI](https://huggingface.co/BAAI/bge-small-zh-v1.5)和 [Qdrant](https://huggingface.co/Qdrant/bge-small-zh-v1.5) 均标注 MIT。按 [MIT](https://opensource.org/license/mit) 保留适用版权及许可全文，列明导出仓库、原文件名和改名，随包原样提供。 | 固定导出仓库没有额外版权行。项目审核人需决定是否接受导出者的公开声明作为权利来源证据。若需确切转换基线或额外署名，向 Qdrant 核实这两项。 |
| 分词器 | 三个固定仓库的完整文件列表均未见独立 NOTICE。按 [Apache 2.0 第 4 条](https://www.apache.org/licenses/LICENSE-2.0#redistribution)保留原有声明，提供全文和 [Google BERT 来源](https://huggingface.co/google-bert/bert-base-chinese)。本次分发的三个 JSON 原样复制，无 LawKB 修改需标识。 | 当前快照未发现待补的 NOTICE。词表匹配不证明衍生链，若将来修改文件、换源或发现上游适用通知，应复核并补入。 |
| ORT CPU | 三份发行归档的 [Microsoft 许可](https://github.com/microsoft/onnxruntime/blob/402979ac1bef89dcd55add41eaa7277c407599eb/LICENSE)及[第三方声明](https://github.com/microsoft/onnxruntime/blob/402979ac1bef89dcd55add41eaa7277c407599eb/ThirdPartyNotices.txt)逐份按 LF 核对。保留全文、免责和禁止背书条件，便携包保持主库字节，DMG 仅重签名，详见[附件复核](rc1-attachment-review.md)。Mbed TLS 通知提供 Apache 2.0 选项，按该选项准备材料。 | 声明列有 Intel MKL，涉及未修改分发和用途约束。若需排除其适用性，须取得对应构建的静态组件清单或微软答复。不可由依赖列表推断所有静态组件。 |
| Eigen | 依 [MPL 2.0 第 3.1 至 3.3 条](https://www.mozilla.org/en-US/MPL/2.0/)提供原许可、源树、补丁和获取方法。已建立免费匿名入口。 | 持续维护下述渠道，保留接收人对源码的 MPL 权利。版本或构建配方变更时重新核对。 |

## 可复核证据

- [固定输入](rc1-license-inputs.json)与[原始核查](rc1-license-audit.md)。读取 94,781,076 字节模型的顶层 protobuf 字段，IR 6，producer_name 为 `onnxruntime.transformers`，producer_version 为 `1.15.1`。未见顶层 doc_string 或 metadata_props。配置指向 `BAAI/bge-small-zh-v1.5`。工具版本不证明权属或确切输入提交。
- 以 `llvm-readobj --needed-libs` 检查与决定表 SHA-256 一致的主库。[逐架构清单](rc1-ort-imports.json)列出 Windows x64 的 19 项、macOS arm64 的 18 项（含库自身标识）和 Linux x64 的 8 项。未见独立 MKL 直接依赖。Windows 使用系统及 VC 运行库，macOS 引用 CoreML 等系统框架，Linux 使用系统 C/C++ 运行库。检测范围限于直接导入，不覆盖运行时加载、静态链接或其他应用组件。

## 源码获取和维护

[随包说明](../../docs/licenses/bge-provenance.md)提供[常用入口](https://raw.githubusercontent.com/randyou/lawkb/main/third-party/sources/lawkb-ort-1.31.0-eigen-source.zip)及上游地址。另可使用[固定提交入口](https://raw.githubusercontent.com/randyou/lawkb/08984c99561f784854bc521b9ac7913712ae11e1/third-party/sources/lawkb-ort-1.31.0-eigen-source.zip)。首次访问 main 返回 503，复验两处均匿名下载成功，4,445,598 字节，SHA-256 为 `39bb61e748c5d59b50a1567bfb97c263c20b259c0b6751e99bcc70c1fdd9c6d2`。两处同属 GitHub，不能抵御整个平台不可用。

发行维护者在发版前和收到失效报告时匿名下载并复算摘要。CI 核对仓库文件与随包说明。保留旧路径和历史文件，升级另建版本。若下载失败，先用固定提交或上游链接提供对应源码，再从已核验备份恢复原路径。若均不可用，暂停相关二进制分发，恢复后复验。
