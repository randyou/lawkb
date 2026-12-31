# LawKB v0.2.2 社区版

本次更新缩小了桌面端和 CLI 的程序体积。两个便携包仍可独立使用，均包含本地检索所需的模型和运行库。沿用 v0.2.1 的工作区格式，无需转换资料。

- Windows 发行包采用单代码生成单元。macOS 和 Linux 采用体积优先编译与薄链接时优化（ThinLTO）。
- 保留文档解析异常恢复机制。未改变检索、拒答、模型或桌面交互逻辑。
- [项目首页](https://github.com/randyou/lawkb/tree/v0.2.2)新增桌面主界面实拍，展示了在本地检索示例资料和查看引用的入口。

## 选择和校验

| 平台 | 桌面端 | CLI |
| --- | --- | --- |
| Windows x64 | [desktop](https://github.com/randyou/lawkb/releases/download/v0.2.2/lawkb-desktop-v0.2.2-windows-x86_64.zip) | [cli](https://github.com/randyou/lawkb/releases/download/v0.2.2/lawkb-cli-v0.2.2-windows-x86_64.zip) |
| macOS · Apple Silicon | [desktop](https://github.com/randyou/lawkb/releases/download/v0.2.2/lawkb-desktop-v0.2.2-macos-arm64.tar.gz) | [cli](https://github.com/randyou/lawkb/releases/download/v0.2.2/lawkb-cli-v0.2.2-macos-arm64.tar.gz) |
| Linux x86_64 | [desktop](https://github.com/randyou/lawkb/releases/download/v0.2.2/lawkb-desktop-v0.2.2-linux-x86_64.tar.gz) | [cli](https://github.com/randyou/lawkb/releases/download/v0.2.2/lawkb-cli-v0.2.2-linux-x86_64.tar.gz) |

[下载 SHA256SUMS](https://github.com/randyou/lawkb/releases/download/v0.2.2/SHA256SUMS)

Windows x64 使用 ZIP，Apple Silicon 和 Linux x86_64 使用 tar.gz。每个平台按需下载 desktop 或 cli，以及同一发布页的 SHA256SUMS。GitHub 自动生成的 Source code 只有源代码。

在下载目录核对所选文件。以下命令以桌面包为例，CLI 请把 desktop 换成 cli。输出必须与 SHA256SUMS 中同名文件的整行摘要完全匹配。若有差异，停止使用并重新获取。

~~~powershell
Get-FileHash .\lawkb-desktop-v0.2.2-windows-x86_64.zip -Algorithm SHA256
~~~

~~~sh
# macOS
shasum -a 256 lawkb-desktop-v0.2.2-macos-arm64.tar.gz
# Linux
sha256sum lawkb-desktop-v0.2.2-linux-x86_64.tar.gz
~~~

完整解压到新目录。包内可用 Python 3 执行 `python verify-package.py . --mode portable`（macOS / Linux 通常用 `python3`）。摘要只能检查文件是否与发布记录相符，不能证明发布者身份。

Windows 从 bin 运行 lawkb-desktop.exe 或 lawkb-cli.exe。macOS 与 Linux 在解压目录运行 `./bin/lawkb-desktop` 或 `./bin/lawkb-cli --help`。如果系统安全策略阻止运行，请保留安全设置，向管理员确认。

## 从 v0.1.0、v0.2.0 或 v0.2.1 升级与回滚

1. 记录原工作区位置，保留旧版目录和配置。先用旧版备份，退出所有使用该工作区的进程，再复制一份完整工作区。备份保存在安装目录之外。
2. 将新版解压到独立目录，使用新程序的完整路径。不要混用旧版 worker、模型或动态库。先在工作区副本上验证，保留原件。
3. 检查资料数量、原文版本和笔记，重建并验证索引，复查熟悉的查询。两种产品切换前要退出前一个进程。
4. 回滚时关闭新版，保留新版产生的数据，使用旧程序打开未改动的原工作区，或将升级前备份恢复到新目录后重建索引。升级后的新增笔记不会自动同步回旧副本。

## 已知限制

- 本版便携包未签名，macOS 未公证。没有系统安装器、自动更新或随包生成式模型。需自行准备合法可用的资料。
- v0.2.0 的 Windows 合成工作区测过升级、索引故障恢复和回滚。本版不声称三平台已完成真机安装、升级、回滚或严格断网验证。
- NVDA 桌面键位全文朗读、跨平台真人读屏、中文输入法多行及屏幕边缘场景仍待复核。
- 离线检索结果不能替代法律专业判断。使用者仍需核对原文、版本及有效期。

程序源码提交和候选包摘要见包内 release-manifest.json。第三方条款与源码获取方式见 LICENSE 和 THIRD_PARTY_NOTICES.md。
