> 以下为开发阶段的构建记录。v0.2.0 正式便携包请参阅[发行说明](release-notes-v0.2.0.md)及[分包策略](community-release-policy.md)。

# 分产品便携开发构建（v0.2.0 M5）

当前阶段只供项目内部开发、兼容性及隔离验证，**不是 RC 或正式发布**。旧 v0.1.0 合包默认构建路径保持不变。待完成 A2.2、B1.1、B1.2 原生验收、P2.3 同一提交产物和 M6 验收后再修改发布工作流、签名路径及产品版本。

## 产品根与兼容约定

| 产品 | 运行入口 | 同目录资源 |
|---|---|---|
| CLI | `bin/lawkb-cli[.exe]`（Linux 安装入口 `lawkb`） | 独立 worker、BGE 模型、ORT、证据策略 |
| Desktop | `bin/lawkb-desktop[.exe]` | 独立 worker、BGE 模型、ORT、证据策略；macOS / Linux 自身品牌图标 |

CLI 不编译 GPUI，不使用无依据的删模型/删 ORT 瘦身。两个产品均含 `bin/lawkb-product.json`：完整性校验检查标识、产品/平台/版本匹配、必需运行库和自有二进制。分产品由标识固定自己的 worker 和 ORT，旧合包与源码调试保留原 `LAWKB_WORKER_BIN` / 环境 / PATH 行为。CLI 原有显式参数、指定模型包与指定证据策略仍可用；CLI 不隐式读取桌面调优、界面和模型连接设置。产品标识不是数字签名；运行前按目录的 `verify-package.py` 核对实际文件。

用户可将两份便携目录并排放置，不可合并它们的 `bin/`。用绝对入口或检查当前 PATH 指向预期版本，再移除旧合包 PATH 项。打包工具不更改系统 PATH、不安装、不删除旧版本。旧 Debian 合包拥有两个命令名；新的独立 Debian staging 通过 `Conflicts: lawkb` 明确拒绝覆盖，CLI 与 Desktop 之间不冲突。用户数据库、备份和设置不属于安装目录；卸载仅删除相应安装根，先关闭该产品。多个客户端不得同时写同一工作区：既有独占锁仍是准入条件。

## 本地命令示例

给定已经校验、可用的本地 BGE 模型包和平台 ORT；不要隐式下载或在错误平台运行产物。以下命令用 shell 中适当的完整路径替换描述性占位符。

```sh
python tools/package_release.py --product cli --profile release --embedding-pack <local-bge-pack> --onnx-runtime-lib <local-ort> --output-root <new-dev-dir>
python tools/package_release.py --product desktop --profile release --embedding-pack <local-bge-pack> --onnx-runtime-lib <local-ort> --output-root <new-dev-dir>
python <new-cli-dir>/verify-package.py <new-cli-dir> --mode development
python <new-desktop-dir>/verify-package.py <new-desktop-dir> --mode development
```

`--skip-build` 可以使用之前编译完成的同一工作树实际 host/worker。CLI 和桌面的 host 仍用原默认 feature，worker 单独启用 `fastembed-embeddings`（避免为 CLI 编译 GPUI 或让 host 依赖不必要的模型执行端）。CLI 与 Desktop 的开发包不能通过 `--mode release/community`，签名命令也不接受其标记，直到验收解锁。使用全新输出根，不覆盖既有分产品目录。版本号仍取 Cargo 工作区当前版本，P2.3 才绑定实际候选版本/SHA。

macOS 与 Linux 仅执行独立布局 staging，不改旧已签名合包流程：

```sh
python tools/package_macos_app_dmg.py --package-dir <mac-desktop-dev-dir> --output-root <fresh-app-container> --stage-split-development
python tools/build_linux_deb.py --package-dir <linux-cli-dev-dir> --output-root <fresh-cli-stage> --stage-split-development
python tools/build_linux_deb.py --package-dir <linux-desktop-dev-dir> --output-root <fresh-desktop-stage> --stage-split-development
```

macOS staging 中为独立 `LawKB Desktop.app`（独立 bundle identifier、ICNS、无 CLI）；暂不签名，不创建 DMG。Linux staging 中 `/usr/lib/lawkb-cli` 与 `/usr/lib/lawkb-desktop` 各自保存完整运行资源，桌面菜单和 hicolor SVG 仅属于 Desktop；暂不安装或发布。实际签名、Finder/Dock/Linux launcher 图标显示是测试环境的验收内容，布局单测不等于实际通过。

## 兼容性测试

`tools/smoke_split_products.py` 在临时合成工作区对比已知旧 Windows ZIP 与新分产品，覆盖帮助/参数、JSON 与标准输出、错误输出和退出码、BGE 混合与词法检索、元数据过滤、工作区独占锁、备份恢复及目录拒绝、桌面调优不影响 CLI。测试显式校验备份数据库 SHA/大小与引用 ID，只有不同安装路径、随机 ID、索引代际、时间等非合同值被归一化。故障注入只在临时复制品上进行，验证缺少自身 worker/ORT 时不借用另一安装的同名文件，不启动桌面、不调用任何模型服务。

Windows、macOS、Linux 各平台完整的真实 GUI、签名、装卸及升级回滚仍须后续按计划验收。M5/P2.3 的发布物生成还被 B1.1/A2.2 真实读屏门禁阻塞。
