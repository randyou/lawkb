# 模型和原生运行库再分发审查

**项目决定为基础模型同意、四项附条件同意、总放行暂缓。** 本轮覆盖 Windows x64、macOS arm64、Linux x86_64 的固定 BGE-small-zh-v1.5 与 ONNX Runtime 1.31.0 CPU。未对整个 Cargo 依赖图、法律数据、用户导入文件或其他模型作许可结论。

2026-12-27 更新见[四项条件复核](rc1-conditions.md)与[RC 附件核对](rc1-attachment-review.md)。下文保留 community.7 审查基线。

## 公开许可核对结论（2026-12-26）

**有条件再分发有公开许可依据。LawKB 尚未完成内部放行。** 本结论仅针对下列固定版本及随包方式。没有代替任何人签署，也没有取得上游单独授权函。

1. **BGE 和 ONNX 导出**。BAAI 模型卡明确允许免费商用。Qdrant 固定快照的 README 只声明 MIT。依据 [MIT 授权原文](https://opensource.org/license/mit)，其覆盖的副本可分发、销售，须保留适用版权和许可通知。就这些授权覆盖的权利而言，条款未要求逐次索取书面许可。建议接受已确认的使用和分发范围，同时核定导出者是否另有应保留的声明。不要将代码作者自动登记为模型权利人。
2. **分词器**。保留两组来源及 Apache 2.0 全文。词表相同不足以确定谁从谁处取得授权。建议确认是否有未随快照提供的原始 NOTICE、上游修改标记或额外版权声明。仅对具体缺口请求上游澄清。
3. **ORT 与 Eigen**。[Microsoft MIT 文本](https://github.com/microsoft/onnxruntime/blob/402979ac1bef89dcd55add41eaa7277c407599eb/LICENSE)覆盖其许可范围内的运行库。建议按实际架构核定第三方组件适用清单，确认受 MPL 约束部分的对应源码能由接收者及时获取，并指定失效链接维护人。源码链接和补丁已核验，不能据此认定每个第三方组件的义务均已履行。参见 [Mozilla 的分发说明](https://www.mozilla.org/en-US/MPL/2.0/FAQ/)。
4. **总放行**。暂缓公开发行，先对上述权利范围、保留声明和源码获取方式作出决定，再绑定实际 RC 版本与摘要。内部审批是本项目的发布流程，不是 MIT 额外要求的权利人逐次许可。

## 四项复核

| 对象 | 已核实的事实与本轮交付 | 人工决定 |
| --- | --- | --- |
| BAAI 基础模型 | [固定模型卡](https://huggingface.co/BAAI/bge-small-zh-v1.5/blob/7999e1d3359715c523056ef9478215996d62a620/README.md)标记 MIT，说明发布模型可商用，并引用 [FlagEmbedding LICENSE](https://github.com/FlagOpen/FlagEmbedding/blob/897baa67c0ffddbfccf4e6776ff55310d67809d4/LICENSE)。保留引用及原许可全文。 | 基础权重没有单独打包。确认基础模型许可对衍生导出的覆盖范围及署名充分性。代码许可中的署名只按来源展示。 |
| Qdrant ONNX 导出 | [固定仓库](https://huggingface.co/Qdrant/bge-small-zh-v1.5/tree/46fbe35fd4374a00fee7de77dfddaeb6dd6a2c59)的 README 仅标 MIT。核对 LFS SHA-256 与 94,781,076 字节大小。仅将 model_optimized.onnx 改名为 model.onnx，未重新转换。配置与对照 BAAI 版本仅模型路径、Transformers 版本两字段不同。 | 仓库没有单独授权文本或导出者版权行。确认署名、再分发权与转换链证据是否充分，缺失时向上游索取确认。对照版本不证明是转换时使用的确切基线。 |
| 分词器 | Qdrant 的 tokenizer.json、tokenizer_config.json、special_tokens_map.json 与 BAAI 对照文件逐字节相同。按 ID 从三组 tokenizer 重建的词表与各自 vocab.txt 一致，共 21,128 项。与 [Google 中文 BERT](https://huggingface.co/google-bert/bert-base-chinese/tree/8f23c25b06e129b6c986331a13d8d025a92cf0ea)词表相同。随包附来源和 Apache 2.0 全文。 | 相同映射不能独立证明衍生关系。确认 Apache 2.0 的适用范围、必要署名、是否需进一步标明上游修改及另附 NOTICE。 |
| ORT CPU | [Microsoft 发布档](https://github.com/microsoft/onnxruntime/releases/tag/v1.31.0)的三份归档摘要均与官方 release API 和资源脚本一致。实际主库分别匹配 community.6 清单。随包保留 Microsoft MIT、完整第三方声明和 Eigen 源码定位。 | 确认第三方条款对选定二进制的实际适用范围、源码提供方式和持续可用性。签名、重新打包及最终附件应在审批范围内。 |

### 随包条件与证据边界

- [MIT](https://opensource.org/license/mit)要求保留版权与许可通知。三份模型仓库快照均未找到独立 LICENSE、NOTICE 或 COPYING 文件。保留明确已知的文本，不虚构导出或分词器权利人。
- [Apache 2.0 第 4 条](https://www.apache.org/licenses/LICENSE-2.0#redistribution)涉及提供许可副本、标注修改、保留适用声明和传递上游 NOTICE。当前只交付固定的 JSON，未额外交付 vocab.txt。词表按 ID 排序并以 LF 结尾的 SHA-256 为 `45bbac6b341c319adc98a532532882e91a9cefc0329aa57bac9ae761c27b291c`。
- [Microsoft 第三方通知](https://github.com/microsoft/onnxruntime/blob/402979ac1bef89dcd55add41eaa7277c407599eb/ThirdPartyNotices.txt)是汇总清单。不得从出现名称推断 CPU 库链接了所有列举组件。逐项关注 MIT、BSD、ISC 的声明保留，Apache 的 NOTICE 和修改说明，以及 Intel MKL 的未修改分发、禁止背书与逆向限制。需要确认这些条款对所选构建是否生效。
- 对可能受 [MPL 2.0 §3.2](https://www.mozilla.org/en-US/MPL/2.0/#distribution-of-executable-form) 约束的 Eigen，已按 [ORT 依赖表](https://github.com/microsoft/onnxruntime/blob/402979ac1bef89dcd55add41eaa7277c407599eb/cmake/deps.txt)核对源码归档，并按 [CMake 配方](https://github.com/microsoft/onnxruntime/blob/402979ac1bef89dcd55add41eaa7277c407599eb/cmake/external/eigen.cmake)在临时目录依次应用两个补丁，均成功。首个补丁还涉及 RandomImpl.h，不能仅凭文件名判断无需关注。已提供源码、补丁链接和获取步骤。仍须确认对应源码是否完整、是否需自行托管以及后续链接失效时的处理办法。

## 2026-12-26 实包核验

[构建 51278470983](https://github.com/randyou/lawkb/actions/runs/51278470983)和[下载后复验 51955654410](https://github.com/randyou/lawkb/actions/runs/51955654410)均对应 `f3c7f06966f3db5cb4afc144f73d7f7dcef238a0`。下表仅用于识别内部验证对象。不得把内部包的审批或摘要移用到最终 RC。

| 便携包 | SHA-256 |
| --- | --- |
| lawkb-v0.1.0-community.7-linux-x86_64.tar.gz | `7e11333cc4059b09480a56070e5db003c5143edc901380b8fa8efe6628bcf3d1` |
| lawkb-v0.1.0-community.7-macos-arm64.tar.gz | `6ef3c8aee0abbaae6477ea43b94607d6a395f853bc0ec0f3351f7c8ea5eed057` |
| lawkb-v0.1.0-community.7-windows-x64.zip | `ff57c73287bf9a373436cbb57f6a6238630af2b9d1447c59d8becbea1a1d78e9` |

- 三个平台均验证了实际下载附件的来源、外层及内层摘要、解包后两份完整声明、模型清单和五个资源文件、对应 CPU 运行库与 community.6 固定值的一致性。[实测记录](rc1-community7-profile.json)含原始附件 ID、清单摘要、统一模型指纹和各 51 次首位检查。
- 新构建另查 macOS app 的 Resources 目录和 Linux 解开的 deb 树。下载后独立核对仅覆盖三个便携包，未重新下载并复验 DMG 和 deb。community.6 的离线回滚记录不视为 .7 的回滚验收。
- [核心 CI](https://github.com/randyou/lawkb/actions/runs/51278418213)、[打包烟测](https://github.com/randyou/lawkb/actions/runs/51278418230)、[macOS 自签名烟测](https://github.com/randyou/lawkb/actions/runs/51278418183)通过。[原生桌面矩阵](https://github.com/randyou/lawkb/actions/runs/51278418247)未通过，Windows 和 Linux 成功，macOS 作业 `158792421843` 未获托管机器而取消。公开发布步骤跳过。

## 工程复核

[33 项输入](rc1-license-inputs.json)逐项记录固定来源。四份 API 响应会更新计数，仅校验身份、版本和相关字段。其余 29 项核对原始 SHA-256。Microsoft 两份文本另按 LF 比对。归档内 macOS 主库按 lib/ 路径选择，避免把 dSYM 调试文件当成发布库。模型与 ORT 的固定摘要见[原始清单](rc1-resource-licenses.md)。

使用 Python 3.13，从项目根目录按清单键名将各 URL 下载至同一临时目录，不要把下载内容提交到仓库。验证命令如下。

```powershell
python tools/check_resource_notices.py --sources .tmp/rc-license
python tools/check_resource_notices.py --package .tmp/extracted-package
python -m unittest discover -s tools -p "test_resource_notices.py"
```

[检查器](../../tools/check_resource_notices.py)逐文件核对选定模型包、实际运行库和两份声明，发现版本漂移、缺失或重复文本时中止。许可文本允许 CRLF 与 LF 的差异，模型和原生库按原始字节比对。使用历史样包二进制和本地资源进行三平台临时组包，三份 THIRD_PARTY_NOTICES.md 按 LF 比对一致，摘要 `0cea46dd976020f19d6a4d40b0d9e08ee17016c044775086d8ebd4fbdd8a5904`。本地工具测试通过 110 项，跳过 3 项。

[原随包声明](../../docs/licenses/bge-onnxruntime-1.31.0.md)保留原文。[新增说明](../../docs/licenses/bge-provenance.md)适用于本轮后新构建的指定资源包，不追溯改变 community.6。所列权利人和条款以原始文本为准。

## 项目决定与剩余条件

2026-12-26 根据项目用户明确采纳上一轮建议的指示，继续采用内置 BGE 与 ORT 的离线包方案。[决定表](rc1-license-decisions.csv)逐项列出范围、摘要、条件和落实情况。项目决定日期与审核签署日期分开。未代签，未取得额外的上游授权函，未对最终 RC 放行。

| 项目 | 项目决定 | 原决定时的条件 |
| --- | --- | --- |
| BGE 基础模型 | 同意 | 保留当前署名和 MIT 文本，版本或交付范围变化时重审 |
| Qdrant 导出 | 附条件同意 | 审核转换权与署名证据。若现有声明不足，向上游请求针对性补证 |
| 分词器与词表 | 附条件同意 | 已保留来源与许可文本，审核 NOTICE 和上游修改声明的完整性 |
| ORT CPU | 附条件同意 | 核实各架构实际包含的组件和 Intel 等条款的适用性 |
| Eigen | 附条件同意 | 确认对应源码的覆盖范围、接收人获取途径、维护人和链接失效处理 |
| 总放行 | 暂缓放行 | 附条件项闭合后核对最终 RC 的平台、版本、摘要、分发渠道与独立法律评审 |

### Eigen 离线备份

使用上文同一输入目录，指定尚不存在的输出文件。工具先核验来源，之后仅打包固定的七项输入及来源、说明。初次演练仅限本地。现已提供[公开下载和维护说明](rc1-conditions.md)。

```powershell
python tools/check_resource_notices.py --sources .tmp/rc-license --eigen-bundle .tmp/rc-license/lawkb-ort-1.31.0-eigen-source.zip
```

本地备份 SHA-256 为 `39bb61e748c5d59b50a1567bfb97c263c20b259c0b6751e99bcc70c1fdd9c6d2`。已从压缩包复核七个输入的摘要，在空目录解出 Eigen 上游源树，确认包含 COPYING.MPL2，并按构建配方成功依次应用两个补丁。备份仅覆盖 Eigen 输入，不包含模型或完整 ORT 源码。接收人现有获取路径见[包内说明](../../docs/licenses/bge-provenance.md)。本地备份不等于公开镜像。
