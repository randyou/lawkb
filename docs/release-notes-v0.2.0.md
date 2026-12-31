# LawKB v0.2.0 社区版

本版将桌面端和 CLI 拆成六个独立便携包。桌面端以问答为主界面，引用可打开原文并返回原位置。工作区、导入、检索调优、生成、索引与备份集中在设置中。用户配置与预设分开保存，支持恢复预设。

## 选择和校验

| 平台 | 桌面端 | CLI |
| --- | --- | --- |
| Windows x64 | [desktop · 194 MiB](https://github.com/randyou/lawkb/releases/download/v0.2.0/lawkb-desktop-v0.2.0-windows-x86_64.zip) | [cli · 176 MiB](https://github.com/randyou/lawkb/releases/download/v0.2.0/lawkb-cli-v0.2.0-windows-x86_64.zip) |
| macOS · Apple Silicon | [desktop · 167 MiB](https://github.com/randyou/lawkb/releases/download/v0.2.0/lawkb-desktop-v0.2.0-macos-arm64.tar.gz) | [cli · 158 MiB](https://github.com/randyou/lawkb/releases/download/v0.2.0/lawkb-cli-v0.2.0-macos-arm64.tar.gz) |
| Linux x86_64 | [desktop · 187 MiB](https://github.com/randyou/lawkb/releases/download/v0.2.0/lawkb-desktop-v0.2.0-linux-x86_64.tar.gz) | [cli · 170 MiB](https://github.com/randyou/lawkb/releases/download/v0.2.0/lawkb-cli-v0.2.0-linux-x86_64.tar.gz) |

[下载 SHA256SUMS](https://github.com/randyou/lawkb/releases/download/v0.2.0/SHA256SUMS)

Windows x64 使用 ZIP，Apple Silicon 和 Linux x86_64 使用 tar.gz。每个平台按需下载 desktop 或 cli，以及同一发布页的 SHA256SUMS。GitHub 自动生成的 Source code 只有源代码。

在下载目录核对所选文件。以下命令以桌面包为例，CLI 请把 desktop 换成 cli。输出必须与 SHA256SUMS 中同名文件的整行摘要完全匹配。若有差异，停止使用并重新获取。

~~~powershell
Get-FileHash .\lawkb-desktop-v0.2.0-windows-x86_64.zip -Algorithm SHA256
~~~

~~~sh
# macOS
shasum -a 256 lawkb-desktop-v0.2.0-macos-arm64.tar.gz
# Linux
sha256sum lawkb-desktop-v0.2.0-linux-x86_64.tar.gz
~~~

完整解压到新目录。包内可用 Python 3 执行 `python verify-package.py . --mode portable`（macOS / Linux 通常用 `python3`）。摘要只能检查文件是否与发布记录相符，不能证明发布者身份。

Windows 从 bin 运行 lawkb-desktop.exe 或 lawkb-cli.exe。macOS 与 Linux 在解压目录运行 `./bin/lawkb-desktop` 或 `./bin/lawkb-cli --help`。如果系统安全策略阻止运行，请保留安全设置，向管理员确认。

## 从 v0.1.0 升级与回滚

1. 记录原工作区位置，保留旧版目录和配置。先用旧版备份，退出所有使用该工作区的进程，再复制一份完整工作区。备份保存在安装目录之外。
2. 将新版解压到独立目录，使用新程序的完整路径。不要混用旧版 worker、模型或动态库。先在工作区副本上验证，保留原件。
3. 检查资料数量、原文版本和笔记，重建并验证索引，复查熟悉的查询。两种产品切换前要退出前一个进程。
4. 回滚时关闭新版，保留新版产生的数据，使用旧程序打开未改动的原工作区，或将升级前备份恢复到新目录后重建索引。升级后的新增笔记不会自动同步回旧副本。

## 已知限制

- 本版便携包未签名，macOS 未公证。没有系统安装器、自动更新或随包生成式模型。需自行准备合法可用的资料。
- Windows 合成工作区验证了升级、索引故障恢复和回滚。macOS 和 Linux 的真实安装、升级及回滚尚未完成，三平台均未完成严格断网验收。
- Windows 微软拼音候选和 NVDA 逐行阅读通过定向验证。数字键盘加号全文朗读仍待验证。真人读屏、其他输入法和跨平台键盘路径覆盖不完整。
- 默认配置下 483 道冻结回归符合预期。这组结果仅表示既有用例没有回退，不能保证新问题的法律结论正确。

产品源码提交为 `95eef62e5e11e064b1b6670f90e1437d9b1cbe02`。发行整理保留程序、模型、分词器和运行库字节。随包 LICENSE 和 THIRD_PARTY_NOTICES.md 包含使用条款及第三方源码信息。
