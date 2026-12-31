# Windows 桌面发行暂存 PE 清单复验

对象为 a879fc4 同源码普通 GUI 本地未签名 EXE。GPUI 0.3.0 默认 `windows-manifest` 由 gpui-kit/base/component 与 gpui_platform 传递启用，Windows GNU 链接时与 Rust 清单资源冲突。原始链接仍提示 `.rsrc merge failure: multiple non-default manifests`，最后选择 GPUI 清单（DPI、asInvoker、Common Controls 等满足，缺 longPathAware）。当前不修改第三方 crate 缓存，不声称原始链接警告消除。

Python `package_release.py` 原生 Windows 实 PE 分支现在复用 `stage_windows_desktop.py`：只按需将未签名桌面输入复制到独立的暂存文件，以 Windows SDK `mt.exe` 添加 `longPathAware=true` 并保留既有清单和资源。现成合格 PE 原样复制、不触发暂存；待修改且带证书目录的 PE 拒绝。先检查并暂存，后签名/计算包摘要。CLI、worker、跨端非 PE fixture 未改。SDK 可由 PATH、配套 FXC 或 SDK 安装目录查找，亦可显式传 `--windows-mt`。`desktop-native.yml` 预留真实暂存 PE 严格校验步骤，尚未远程运行。

- 原始 EXE SHA-256 `1ab79431524e11729dd3d0e9be22e42b6002e12a48e2bfe6315ce2eeab814128` 保持不变，打包后 `daefdb254894d33186f8269b707b2022149684db246b8623d5bb50a7e0ed54c2`。源、包的 10 个代码、数据、重定位等 PE 节字节一致（含 `.text`）；仅 `.rsrc` 有变化。已合格包重新执行暂存入口（不应调用 SDK）时逐字节相同。
- `check_windows_desktop_manifest.py --require-long-path --min-stack-reserve-mib 16` 对真实打包 EXE 无告警通过；保留 asInvoker / uiAccess=false、Windows 10、Common Controls v6、PerMonitorV2、SegmentHeap、16 MiB 栈与品牌 ICO 10 层。
- Windows 独立桌面包静态校验 8 组件、16 文件、11 声明，通过。隔离模拟启动入口可响应，正常退出 0，交付 profile 空。普通本地开发预览 `dist/desktop-local-manifest-v020`，未签名，不是正式候选；原包完整保留。
- 15 项 manifest 专项通过（含已有合格 PE 原样复制、非空证书目录拒绝、冲突/坏清单拒绝、SDK 缺失拒绝）；跨端包装 fixture 16 项（1 skipped）通过；Python 全套 146 项（3 skipped）通过。原始日志 `.tmp/manifest-retake-python-all.log`、`.tmp/manifest-cross-package.log`、`.tmp/manifest-retake-package.log`。

本次仅闭合 Python 打包的成品清单暂存与本地正常启动，不替代真实长路径索引/重建验收。系统 `LongPathsEnabled`/Lance 路径处理、GNU 链接警告根因、旧 PowerShell 合包流程与正式同 SHA 签名/三端安装均仍待处理。未改系统注册表、未签名、未推送。
