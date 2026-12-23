# community.6 三平台离线验收

[运行 51264797507](https://github.com/randyou/lawkb/actions/runs/51264797507) 使用验收脚本提交 `ba4d26f`。测试对象是[旧包 community.5](https://github.com/randyou/lawkb/actions/runs/50749678757)（`76b314f`）和[候选 community.6](https://github.com/randyou/lawkb/actions/runs/51249294055)（`5a56ce7`）。本次没有重编译测试对象。macOS 首次因未分配到机器取消，仅重试该作业后通过。

同一脚本提交的[核心 CI](https://github.com/randyou/lawkb/actions/runs/51264637141)、[桌面端](https://github.com/randyou/lawkb/actions/runs/51264637279)和[打包烟测](https://github.com/randyou/lawkb/actions/runs/51264637210)通过。核心 CI 的 macOS 作业因未获机器重试两次。后续本地归档工具和记录单独验证，工具测试通过 107 项、跳过 3 项。

## 交付清单

| 环境 | 实包清单 | 恢复证据 | 原生交付形式与实测 |
| --- | --- | --- | --- |
| Windows x64 | [8 项](../../release/community.6/manifest.windows-x86_64.json) | [演练](../../release/community.6/drill.windows-x86_64.json) | ZIP 并排解压，干净用户目录，两个版本的 CLI、worker 和桌面程序均设出站阻断规则，三个防火墙配置均开启。 |
| Linux x86_64 | [8 项](../../release/community.6/manifest.linux-x86_64.json) | [演练](../../release/community.6/drill.linux-x86_64.json) | tar.gz 并排解压。另在临时机器用 dpkg 安装 .5、升级 .6、降级 .5，逐次验证版本、目录与 CLI/BGE，最后卸载。 |
| macOS arm64 | [10 项](../../release/community.6/manifest.macos-arm64.json) | [演练](../../release/community.6/drill.macos-arm64.json) | tar.gz 并排解压。另只读挂载 DMG，在临时目录依次复制 .5、.6、.5，每次深度验签并运行包内 CLI 帮助。 |

先联网取固定附件并准备系统依赖。Linux 在隔离网络命名空间内运行安装和测试，macOS 用沙箱限制便携包测试及 app 内 CLI 的出站 IP 连接。DMG 挂载、复制和验签由宿主系统执行。Windows 阻断范围为指定进程。没有将整台宿主机断网。

## 工程校验

1. 对照原构建仓库、工作流、提交、外层 SHA-256、内层包及校验文件，核对[旧版](rc1-hosted-profile.json)与[新版](rc1-community6-profile.json)记录的原始清单摘要。检查包内许可补充声明、组件文件大小与摘要及 BGE/ORT 资源。
2. 三平台均由旧版导入合成材料并建立 5 条记录的索引，备份到新位置，用新版恢复并重建。新版再次备份，恢复到另一个空目录。旧版用原备份独立回滚。检查初始、升级、恢复和回滚后的记录摘要、版本、首位、证据状态及模型指纹，复查原工作区。对照两份备份的源对象，均为 1 个。
3. 两个版本均拒绝数据库被破坏的备份，未生成无效目的工作区。覆盖已有工作区的尝试被拒绝，原数据仍可检索。两端数据库结构版本均为 4。

## 与开发清单的差异

开发模板严格校验的 10 项历史错误是源码阶段的记录。候选清单从实包原件派生，保留实际相对路径、大小和 SHA-256，并引用原始摘要。CLI、worker、桌面、策略、模型包及 ORT 已交付，模型项指向包内模型清单。另有两项内置组件，macOS 另含证书和签名证据。可选 llama 运行库没有交付，按原包记录排除。

Windows 策略文件为 8573 字节，Linux 和 macOS 为 8168 字节。对照仓库策略按 CRLF 和 LF 编码后分别匹配三份原始摘要。

三平台各自的离线验收项仅在上述范围内关闭。[生成器](../../tools/rc_inventory.py)以原清单摘要和恢复记录为依据，复验步骤见[发行检查表](../../docs/release-checklist.md)。在托管机对解包根目录进行组件字节校验，再在本地以严格模式验证派生清单结构。每份均返回同一个未决项 `production-embedding-model-pack`。实际再分发决定仍待记录。未改写开发模板、签名附件或审批状态。

本次范围不包括跨 schema 降级、升级后新增数据合并、真实断电与磁盘损坏、物理 GPU、全新物理机、Gatekeeper 首次下载体验或最终 RC 包。独立法律评审及最终附件复核仍待完成。
