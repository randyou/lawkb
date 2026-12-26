# 0.1.0-rc.1 内部附件复核

2026-12-27，提交 `08984c99561f784854bc521b9ac7913712ae11e1`。内部候选附件通过工程复核。未创建标签或公开 Release。若重新构建或签名，须重新核验新文件的摘要，不能沿用本表。

[核心 CI](https://github.com/randyou/lawkb/actions/runs/51959306561)、[原生桌面](https://github.com/randyou/lawkb/actions/runs/51959306475)、[打包烟测](https://github.com/randyou/lawkb/actions/runs/51959306505)、[候选构建](https://github.com/randyou/lawkb/actions/runs/51959391918)和[实包验证](https://github.com/randyou/lawkb/actions/runs/51985432989)均通过。原生桌面包含 macOS GPUI。打包第 4 次尝试获得 macOS 托管机器，沿用同一运行的其他平台产物，发布步骤跳过。

## 文件与验证

[全量摘要与作业附件 ID](rc1-attachments.json)保留下载归档、内层文件、签名和证据文件的 SHA-256。按 GitHub 记录核对下载大小及摘要，再将下列文件逐一与随附校验文件比对。三个便携包均解包执行 community 模式验证，核对模型、运行库和两份完整许可材料。[三平台下载实测](rc1-profile.json)的来源提交、运行 ID、附件 ID、内外摘要、清单摘要与独立下载结果一致。每平台导入 5 项，51 次首位检查通过。

| 文件 | SHA-256 |
|---|---|
| `lawkb-sbom.cdx.json` | `154bda6f3e5fe5c2b6bd6d71d622355a8fa22dc5a140648294c4822bd4cb688d` |
| `lawkb-v0.1.0-rc.1-linux-x86_64.tar.gz` | `7a19acb51f0a8ea72835ebafa9f42deeba12ccced0e8e17547e774a778739ae7` |
| `lawkb_0.1.0~rc.1_amd64.deb` | `041b35fb43f99c3353f50acab34f1a58dc1b2eaca6d0c396affc570321edf423` |
| `lawkb-v0.1.0-rc.1-windows-x64.zip` | `a1b9a1f34777188d4e67332696e39ec73bda7df0c46a0affcc17f29dab863d13` |
| `lawkb-v0.1.0-rc.1-macos-arm64.dmg` | `e617b4c3f66b80238b21eab4c120f621f33c24a013436410baaabf24adfbee36` |
| `lawkb-v0.1.0-rc.1-macos-arm64.tar.gz` | `175c90e75a7f96332e407052c3754e0607a46d74f4d73c0cf82210f1da75a6bc` |

- **macOS**。核对 DMG 摘要、hdiutil 验证、挂载后目录树摘要和严格代码签名记录。DMG 的声明与便携包一致。从 UDZO 的 blkx 表解压 APFS 数据，以便携库内偏移 8,008,192 处的 1 KiB 定位候选库，按清单长度取出并核对完整 SHA-256。Mach-O 两版本的签名均从偏移 44,449,824 开始，之前仅 __LINKEDIT 的 vmsize、filesize 和 LC_CODE_SIGNATURE 的 datasize 共 8 个字节不同。其余内容逐字节相同。自签名，未公证。
- **Linux**。用独立临时密钥环和附带公钥复验 tar.gz、DEB、发布证据和 SHA256SUMS 的四份签名，核对全部汇总摘要。DEB 版本为 `0.1.0~rc.1`，托管安装记录与 DEB 摘要匹配，已卸载且保留用户哨兵文件。自签名不提供独立身份担保。
- **Windows**。便携 ZIP 未做代码签名。实测覆盖包验证、导入、桌面启动和检索。
- **SBOM**。CycloneDX 版本字段为 0.1.0-rc.1，650 个 Cargo 组件。与[预备清单](rc1-readiness.md)的摘要相同。模型及运行库另见[条件核查](rc1-conditions.md)。

## 尚未放行

保留原清单警告。三平台均有平台核验及生产模型包待审项，Linux 和 macOS 的离线验收、Windows 清单中的跨平台验证状态未改写。旧版升级与回滚演练未覆盖此次候选。483 题独立法律评审、资源审批和最终公开放行仍待完成。未将社区模式通过记为严格发布模式通过。
