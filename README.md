<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/logo-reverse.svg">
    <img src="assets/brand/logo.svg" alt="LawKB" width="238">
  </picture>
</h1>

用自己的资料建立本地法律知识库。输入问题，查看相关条文，沿引用回到具体版本的原文，并把笔记留在工作区里。

LawKB is a local-first legal research tool with a desktop app and a standalone CLI. Bring your own documents. Search works offline.

[下载 v0.2.1](https://github.com/randyou/lawkb/releases/tag/v0.2.1) · [升级与回滚](docs/release-notes-v0.2.1.md) · [使用与开发](docs/usage.md) · [反馈问题](https://github.com/randyou/lawkb/issues)

![LawKB 桌面主界面显示合同归档问题和四条可打开原文的本地引用](assets/screenshots/desktop-main.png)

*Windows 桌面端实拍。图中《合同档案管理办法（示例）》为虚构资料。*

## 选择一个包

日常查阅和做笔记选 **桌面端**。批量导入、脚本和结构化输出选 **CLI**。每个包都包含独立的解析进程、BGE 嵌入模型和 ONNX Runtime，只需下载所用的产品。

| 平台 | 桌面端 | CLI |
| --- | --- | --- |
| Windows x64 | [desktop](https://github.com/randyou/lawkb/releases/download/v0.2.1/lawkb-desktop-v0.2.1-windows-x86_64.zip) | [cli](https://github.com/randyou/lawkb/releases/download/v0.2.1/lawkb-cli-v0.2.1-windows-x86_64.zip) |
| macOS · Apple Silicon | [desktop](https://github.com/randyou/lawkb/releases/download/v0.2.1/lawkb-desktop-v0.2.1-macos-arm64.tar.gz) | [cli](https://github.com/randyou/lawkb/releases/download/v0.2.1/lawkb-cli-v0.2.1-macos-arm64.tar.gz) |
| Linux x86_64 | [desktop](https://github.com/randyou/lawkb/releases/download/v0.2.1/lawkb-desktop-v0.2.1-linux-x86_64.tar.gz) | [cli](https://github.com/randyou/lawkb/releases/download/v0.2.1/lawkb-cli-v0.2.1-linux-x86_64.tar.gz) |

请同时下载 [SHA256SUMS](https://github.com/randyou/lawkb/releases/download/v0.2.1/SHA256SUMS)，在解压前核对摘要。社区便携包未签名，macOS 未公证。只从项目发布页获取文件，遵守系统及组织的安全策略。不要将新旧版本或两个产品解压到同一目录。

## 第一次使用桌面端

1. 完整解压，运行 `bin/lawkb-desktop`，Windows 运行 `bin\lawkb-desktop.exe`。保留同目录下的模型、配置和动态库。
2. 打开 **设置 → 工作区与资料**，在安装目录之外选择可写的工作区。程序会记住工作区路径。
3. 导入一份有权使用的资料，核对来源、版本和有效期。在 **索引与备份** 中查看索引状态。
4. 回到对话，输入文中关键词。打开引用查看原文，按 `Esc` 返回。证据不足时程序会阻止生成，可先检查资料、筛选条件和索引。

设置中的调优参数单独保存，支持恢复预设。切换到 CLI 前先关闭占用同一工作区的桌面程序。

## 用命令行试一次

在解压后的 CLI 目录选择一组命令。每次运行都会创建新的临时演示目录，下面的资料仅用于检索演示。请把正式资料保存在持久工作区。

**Windows PowerShell**

~~~powershell
& {
    $ErrorActionPreference = 'Stop'
    $demo = Join-Path ([IO.Path]::GetTempPath()) ("lawkb-" + [guid]::NewGuid())
    New-Item -ItemType Directory -Path $demo | Out-Null
    Write-Output $demo
    Set-Content -LiteralPath "$demo/sample.txt" -Encoding utf8 -Value '合同样例用于检索演示。'
    ./bin/lawkb-cli.exe --workspace "$demo/kb" init
    ./bin/lawkb-cli.exe --workspace "$demo/kb" import "$demo/sample.txt" --kind regulation --external-version-id demo-v1 --status effective --effective-from 2026-01-01
    ./bin/lawkb-cli.exe --workspace "$demo/kb" index rebuild
    ./bin/lawkb-cli.exe --workspace "$demo/kb" search "合同样例" --explain
}
~~~

**macOS / Linux**

~~~sh
(
    set -eu
    demo=$(mktemp -d)
    echo "$demo"
    echo "合同样例用于检索演示。" > "$demo/sample.txt"
    ./bin/lawkb-cli --workspace "$demo/kb" init
    ./bin/lawkb-cli --workspace "$demo/kb" import "$demo/sample.txt" --kind regulation --external-version-id demo-v1 --status effective --effective-from 2026-01-01
    ./bin/lawkb-cli --workspace "$demo/kb" index rebuild
    ./bin/lawkb-cli --workspace "$demo/kb" search "合同样例" --explain
)
~~~

首行输出为演示目录，请记下该路径。继续查看[索引、备份与恢复示例](docs/usage.md)。

## 数据、模型与边界

- 发行包不包含法规库或生成式大模型。支持 UTF-8 文本、Markdown、DOCX、HTML 和有文字层的 PDF。扫描件需先自行 OCR。
- 本地检索不需要生成服务。可在 **模型与生成** 中配置服务。授权远程生成前，请确认允许将问题和证据片段发送到所选服务。
- 资料的完整性、时效和适用范围取决于导入内容。使用前请核对官方原文和生效日期。检索与生成结果仅供研究参考。
- [已知限制和平台验证范围](docs/release-notes-v0.2.1.md#已知限制)包含读屏、输入法与离线安装的验证情况。

## 开发与许可

[贡献指南](CONTRIBUTING.md) · [架构](docs/architecture/minimal-hybrid-kb-design.md) · [桌面设计规范](docs/design/desktop-guidelines.md) · [依赖清单](docs/sbom-and-licenses.md)

项目代码使用 [MIT 许可证](LICENSE)。模型、运行库和第三方代码的条款及源码获取方式见[第三方声明](release/THIRD_PARTY_NOTICES.md)。导入资料的权利归相应权利人所有。
