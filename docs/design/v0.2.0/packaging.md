# v0.2.0 发行包拆分提案

**建议分包，同一版本发布。** 首先按用户入口拆出 Desktop 和 CLI。两者沿用一个仓库、一个 tag、一个工作区格式、一套引擎和证据预设。下载页按用途分区，分别列支持平台、包内容、校验和升级说明。暂不单独推进 CLI 的版本节奏。本提案不更改 v0.1.0 附件。

## 为什么拆，拆到哪一层

桌面用户需要开箱即用的聊天、无障碍和图形恢复。自动化用户关心无显示环境、稳定的参数、JSON、退出码和依赖最小化。两端分别在 [桌面 Cargo.toml](../../../crates/lawkb-desktop/Cargo.toml) 和 [CLI Cargo.toml](../../../crates/lawkb-cli/Cargo.toml) 直接依赖 `lawkb-app`。桌面经 [DesktopService](../../../crates/lawkb-desktop/src/service.rs) 调用 `KbApp`，可在不调用 CLI 的条件下设计验收。

当前 [Windows 脚本](../../../scripts/package-windows.ps1) 和 [Unix 打包器](../../../tools/package_release.py) 都收集 CLI、worker 与桌面二进制。模型路径也有 [WorkerClient](../../../crates/lawkb-app/src/embedding.rs) 依赖。拆分必须覆盖构建目标、资源定位、校验、签名、恢复与发布附件清单。只从压缩包删除一个可执行文件会留下错误的依赖假设。

|下载层|推荐对象与内容|独立验收|
|---|---|---|
|`lawkb-desktop-v{version}-{target}`|普通用户首选。GPUI Kit 桌面、匹配 worker、BGE、分词器、ORT、预设、说明与许可。沿用 Windows ZIP、macOS DMG/便携包、Linux deb/便携包|干净机器无 CLI、断网、PATH 无开发工具，验证导入、语义检索、读屏、备份、恢复、升级与回滚|
|`lawkb-cli-v{version}-{target}`|终端和 CI。CLI、匹配 worker、BGE、分词器、ORT、预设、CLI 文档与许可。优先提供 ZIP / tar.gz，不含 GPUI 及桌面资产|无图形会话即可使用。无可选资源时清楚提示能力边界，词法检索、JSON、退出码、恢复可独立通过|
|`lawkb-semantic-v{version}-{target}`|拟议可选离线附件，供独立 CLI 增加语义检索。模型、转换说明、分词器、目标平台 ORT、兼容声明、清单与许可|配套 worker 在没有 ORT 时仍可启动词法路径。资源存在时两端相同输入和预设得到一致的证据判定|

**M1 决策**　[Windows 资源对照](../../../reports/acceptance/v0.2.0/m1.md)确认移除模型会改变默认向量指纹，v0.2.0 采用自包含 CLI，精简包推迟。 语义附件是优化项。在无 ORT 启动、兼容与资源定位实测通过前，CLI 包继续自带匹配 BGE/ORT，保证既有语义行为。若精简版会破坏 v0.1.0 自动化默认语义，沿用自包含 CLI，精简留到后续。桌面始终提供完整离线包。双端用户可显式指定已验证、版本兼容的只读资源目录，避免重复下载。禁止自动扫描另一安装目录并隐式加载其动态库。独立完整包双装有重复占用，分包本身不保证节省模型体积。

## Windows 桌面成品清单

Python 打包器对 Windows 实际桌面 PE 在签名/摘要前执行资源暂存：仅缺 `longPathAware` 的未签名桌面副本使用 SDK `mt.exe` 补足；已合格 PE 字节保持不变，有证书目录而需改动时拒绝。打包后核对 DPI、权限、兼容性、Common Controls、SegmentHeap、16 MiB 栈和品牌图标。可显式指定 `--windows-mt`。不修改 CLI/worker 或开发构建产物；原始 GNU 链接警告、系统与索引层长路径验收仍独立记录。见[实测](../../../reports/acceptance/v0.2.0/windows-desktop-manifest-staging.md)。

## 共享边界与兼容

- `lawkb-engine`、`lawkb-app`、worker 协议、工作区迁移、检索和引用判定保持一致。每个安装根保留自己的 worker、运行库查找规则、清单与卸载记录。两端同时使用一个工作区须遵守现有锁和迁移规则，冲突时报告占用并提供可恢复路径。回滚先确认工作区格式兼容。
- CLI 专注脚本契约、批量导入、诊断与维护，不读取桌面外观或隐式调优。桌面自带备份、恢复和诊断入口。显式导入相同配置、模型、语料、时间与筛选后比较结果，不能因桌面调优悄悄改变脚本输出。
- 附件按 `product`、目标、版本和能力声明必需/可选文件、worker 协议、模型指纹、ORT ABI 与许可文件。校验器拒绝缺件、错平台或篡改。各包随附实际包含组件的许可、源码获取说明、摘要与签名。沿用源码渠道与许可复核流程。
- v0.1.0 合包用户迁移时先检查现有 CLI 脚本、PATH、链接和 Linux 包所有权。提供并行安装和切回旧版说明，不覆盖原目录。原脚本依赖的 CLI 删除前必须给出明确迁移路径。任一端卸载后另一端可独立启动，用户资料和独立资源保留。
- 发布流程按产品选择构建和验收，并统一校验同一 SHA 的共用部分。桌面按三平台无障碍矩阵验收，CLI 增加无显示服务环境与输出契约测试。共享工作区、策略、兼容或许可失败时阻断相关包。先在候选版验证，不重打既有正式包。
