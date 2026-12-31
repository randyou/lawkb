# LawKB 版本计划

## v0.2.2 体积优化

- [x] README 增加 Windows 主界面实拍，核对图像和引用路径。使用合成资料。
- [x] 对照现有 Windows 发行参数，验证 CLI、桌面与 Worker 的独立构建和显式覆盖。见[同机测试](https://github.com/randyou/lawkb/actions/runs/52977895858)。
- [x] 更新 v0.2.2 版本、下载与回滚说明，核对依赖清单和 README 链接。Windows 本地 Python 测试 158 通过、3 条件跳过。
- [ ] 核验三端独立便携包、桌面与核心测试及公开下载摘要。

## v0.2.1 一工作日维护版

- [x] d4d9383 隔离 CLI 示例目录并修复桌面规范断链。Windows 使用上版 CLI 连续两次检索成功，原有文件与工作区未改变。
- [x] 20a035c 归档内容和权限复核、拒绝异常载荷变更。版本整理后 Python 156 通过、3 条件跳过，SBOM 与锁文件一致。
- [ ] 三平台正式分包、原生桌面和匿名下载结果以对应工作流与发布记录为准。后续继续补齐三端实际断网、安装升级回滚和读屏、输入法边缘场景。历史结果不代替新验证。

## v0.2.0 社区版

- [x] 桌面端和 CLI 独立分包，三平台六份附件核验通过。见[发行说明](../docs/release-notes-v0.2.0.md)和[校验摘要](../release/0.2.0/SHA256SUMS)。
- [x] 整理 README、CLI 演示、备份恢复、签名状态和回滚说明。Windows 合成资料命令验证通过。
- [ ] 后续继续三端真人读屏、输入法、实际断网及 macOS / Linux 升级回滚。社区版接受这些已知限制，保留未验证状态。

## 历史开发记录

- [x] 对照设计稿调整会话行、消息气泡、回答标识和原文栏。7 个实窗状态、选中行及封面边界、3 套原生回归和普通包隔离实启通过。详见[聊天布局验收](../reports/acceptance/v0.2.0/chat-layout-windows.md)。
- [x] 引用整行打开与焦点返回、46 px 行距、原文浅色封面、200% 阅读器及普通包实启通过。见[引用行验收](../reports/acceptance/v0.2.0/citation-layout-windows.md)。
- [x] 设置搜索/分类、固定底部还原与撤销、取消确认/草稿保护；3 个设计阈值、暗色窄窗、75 项同窗路径回归及普通包隔离实启通过。见[设置中心验收](../reports/acceptance/v0.2.0/settings-center-parity-windows.md)。
- [x] 实际导入/索引的两合成版本记录、不同效力/完整版本 ID、浅色/暗色/200% 高对比度、精确原文身份和 UIA TextPattern/焦点/合成笔记回归。见[多版本原文复验](../reports/acceptance/v0.2.0/versioned-reader-windows.md)。
- [ ] 继续核对真实法律语料同 Work 版本归并、字体、全页逐像素一致及真人读屏；同候选三端门禁未关闭。

- [x] Windows 打包移除 DXC 回退并拒绝显式误配。相同驱动改用 SDK FXC 后恢复窗口，隔离采集 7/7。上一轮品牌预览仅做静态验证，不再作为启动基线。

- [x] Windows 品牌资源构建新增 embed-resource 后重新生成锁定 Cargo SBOM（650→657，无删除；7 项许可证声明 MIT 或 MIT OR Apache-2.0），离线可重现及五专项通过。
- [x] 工作树、逐功能提交、产物分类与交接要求已写入 AGENTS.md。
- [x] 侧栏和 README 共用品牌素材，普通 Windows 包内图标 10 层与 Shell 大小图标通过，macOS 和 Linux 打包结构通过。见[品牌验收](../reports/acceptance/v0.2.0/desktop-brand-windows.md)。
- [x] Python 独立 Windows 桌面打包前统一成品 PE 清单：longPathAware、图标、DPI、权限、栈、实启与专项/全套 Python 通过。见[Windows 清单暂存](../reports/acceptance/v0.2.0/windows-desktop-manifest-staging.md)。
- [ ] 签名后复查任务栏、Dock 和 Linux 启动器。GNU 原始链接合并警告、真实长路径 Lance 索引/重建及同候选验收仍未闭合；旧 PowerShell 合包未改。

- [x] fd6f632 的 Windows、Linux 核心和原生桌面，以及三端打包烟测通过。历史工作树已在本地归档分支 07dc575 整理，验收摘要见该提交 reports/acceptance/v0.2.0/ci-pr2-fd6f632.md。新临时采集输出使用 .tmp/。
- [ ] macOS 核心、桌面、自签作业未取得运行器，待授权复验。继续同版输入法、真人读屏、候选评测及三端安装升级回滚验收。

## v0.2.0 独立视觉验证

- [x] P2.2 Windows 普通独立桌面/CLI：真实 UIA 查询及自身 worker/ORT 模块；同库 CLI 读写及另一桌面都被独占锁拒绝，异库成功，退出后重试与原块 ID 不变。临时镜像缺自己 worker/ORT 安全失败且不借他包；自动恢复错误保留真实原因。52 单测、5 原生烟测、普通包实启。原项目 `reports/acceptance/v0.2.0/split-desktop-isolation-windows-handoff.json`。正式安装卸载/迁移回滚与三端候选仍未验。

- [x] U2.3 Windows 原生窗口（合成 loopback）：预览取消/改变问题/改变模型零连接，5 次逐次明确授权仅发送实际可访问预览的有效 E1；中途及首包前取消、断流不作成功、迟到丢弃、可查本地原文并重新确认重试。持续终态和可访问预览已修。51 单测、五原生烟测通过。原项目 `reports/acceptance/v0.2.0/generation-consent-windows-handoff.json`；不替代真人读屏、IME、三端或候选门禁。

- [x] 原文阅读：1440×920 四状态的分割线与输入栏原稿锚点相同；长引用翻页回到顶部，标题栏按钮关闭并还原焦点；未保存笔记按条文块和版本隔离，合成数据实际保存验证。50 单测、五原生烟测通过。原项目 `reports/acceptance/v0.2.0/reader-anchor-windows-handoff.json`。

- [x] Windows 设计稿输入栏与低窗高：紧凑四边、宽窗纵向两边实测对齐；200% 给正文释放 174px。四行输入、焦点与反馈零位移验证，后台独立桌面的 UIA 导航已验证。详见原项目 `reports/acceptance/v0.2.0/dock-responsive-windows-handoff.json`。

- [x] 基于 e4f89ea，宽屏侧栏收放、窄屏遮罩与焦点循环、原文工具栏等分。Windows driver 46 项测试，导航、会话、设置三套烟测通过。证据在原项目 reports/acceptance/v0.2.0/visual/rail-tab-final/capture.json 及 visual-parity-plan.md。
- [x] 原文抽屉键盘焦点、设置行高与 96 DPI 回归检查 tools/check_settings_parity.py。46/46 与三套烟测通过，原项目 reports/acceptance/v0.2.0/visual/settings-round5 留存实窗。普通预览 dist/desktop-local-visual-density-284993f7 静态验包通过。
- [x] 新建会话快捷键、引用去重、检索详情和原文效力标记。Windows 47 项测试和三套烟测通过，原项目 visual/chat-final 实窗及 dist/desktop-local-visual-chat-2b15f778 静态验包。
- [ ] 核对字体与对话内容、最终 IME、长路径及三端真实读屏。保留 A2.2、B1.1、R1.2，未提交、未推送。


Source plan: [tasks/plan.md](plan.md)  
Spec: [最小个人法律知识库架构设计 v0.2](../docs/architecture/minimal-hybrid-kb-design.md)

> 约定：路径是实施时的建议位置，不是已存在代码。每个任务由一个 owner 在独立 worktree 完成；共享清单、公共枚举和 migration registry 由 Integrator 合并。任务关闭前必须勾选验收与验证项。

## Audit Snapshot — 2026-12-27

审计基线：`df1deb5`（0.1.0 三平台内部附件与离线复验通过，第四十四波评测 483/483，维护者已确认发行）。
状态图例：`[x]` 当前 v0.1 基线完成；`[~]` 部分完成；`[ ]` 尚未开始。  
此矩阵是任务总体状态；下面卡片中原始验收复选框用于记录完整验收细节，不替代本审计结论。

### 累计新增证据（截至第四十四波，2026-12-21）

- **[第四十四波验收条件与开放问题排序](../reports/eval/wave44-refusal.md)** 43-013 恢复作答，31-004、023、046 均升至首位。旧题 453/453，反例 179/179。新集首轮 30/30，反例 12/12。合计正例首位 292/292。开发集 104/104，Rust 库测试 130 项、Clippy 和 Windows Release 构建通过。见[逐题证据](../reports/eval/wave44-evidence.json)。

- [x] [community.6 三平台离线演练](../reports/acceptance/rc1-offline.md) `ba4d26f` 复用 .5 / .6 原包，运行 `51264797507` 与核心 CI、桌面端、打包烟测均通过。schema 4 升级、恢复、回滚、损坏备份与覆盖拒绝均通过，另测 Linux deb 升降级、macOS DMG 替换。已归档[按平台生成的清单与证据](../release/community.6/)。本地工具测试 107 通过、3 跳过。

- [x] [模型及运行库工程核验](../reports/acceptance/rc1-license-audit.md) 已核对 33 项上游输入，补充 FlagEmbedding 许可、词表来源和 Apache 2.0 全文、Eigen 源码与补丁。提交 `f3c7f06` 构建 `51278470983` 和[下载后实包复验](../reports/acceptance/rc1-community7-profile.json) `51955654410` 三平台通过。工具测试 110 通过、3 跳过。
- [x] [公开许可核对](../reports/acceptance/rc1-license-audit.md) 已复核 MIT 的商用与分发范围、Apache 2.0 及 MPL 2.0 条件，重验上游输入、ORT 归档和三个本地验证包，补齐六项审批的证据链接。未代签或放行。

- [x] [六项项目决定](../reports/acceptance/rc1-license-decisions.csv) 已登记，BGE 同意、四项附条件同意、总放行暂缓。已绑定 community.7 范围与摘要，[Eigen 离线备份与补丁重放](../reports/acceptance/rc1-license-audit.md)通过，未代签或发布。新增备份功能后工具测试 111 通过、3 跳过。
- [x] [四项授权条件复核](../reports/acceptance/rc1-conditions.md)已完成公开许可和工程证据核查。Eigen 主分支和固定提交入口均匿名下载通过。签署保持独立。
- [x] `08984c9` 的原生桌面 `51959306475` 含 macOS、核心 CI、打包烟测通过。[RC 附件复核](../reports/acceptance/rc1-attachment-review.md)覆盖构建 `51959391918` 的三个便携包、DMG、DEB 及 SBOM，实测 `51985432989` 每平台 51 次首位检查通过。
- [x] [v0.1.0 工程收尾](../reports/acceptance/v0.1.0-readiness.md) 提交 `df1deb5`，核心 CI、原生桌面、打包烟测、构建 `51987091399` 和实测 `52000770022` 通过。已复核 21 个待发文件，SBOM 650 项。修正发布筛选，补入 SHA256SUMS，排除内部安装日志。本地工具测试 114 通过、3 跳过。
- [x] 三平台离线升级、恢复、回滚和故障拒绝已补验。[community.7 → RC.1](../release/0.1.0-rc.1/) 运行 `51987105544`，[RC.1 → 0.1.0](../release/0.1.0/) 运行 `52001887439`。仅限 schema 4，跨 schema、断电和物理机未验。
- [x] [自动授权判断](../reports/acceptance/v0.1.0-auto-license.md)复核 21 个待发文件、固定上游材料和 14 份构建输入。ONNX 建议按 MIT 分发，ORT 附条件，尚无完整静态链接证明。
- [x] [483 题自动复核](../reports/eval/v0.1.0-auto-review.md)已校验 114 份材料。首轮 292 可回答、190 应拒答、1 存疑。对照 482 一致。保留 R205 复议、R469 场景限定和原题标签。
- [~] **公开发行** 维护者已确认并指示发布 v0.1.0。原构建 `df1deb5` 的 21 个附件已重新核验，待 GitHub 草稿核对、公开发布和下载复验。保留历史审批与评测记录，不代签。

- [ ] 第四十五波优先验证跨法规用途限制、审查时点和协议形式的泛化，加入同主题不同主体、例外和否定条件的对照题。回归 483 道旧题，保持 191 道反例拒答及 292 道正例首位，另建冻结集。推进独立标签复核，RC 继续暂缓。

- **[第四十三波明确引用与候选排序](../reports/eval/wave43-refusal.md)** 42-002、RC1-13-1、31-006 升至首位。[首轮](../reports/eval/wave43-evidence.json)旧题 422/423，新集 29/30。[修复 35-023 后复验](../reports/eval/wave43-recheck.json)旧题 423/423，正例首位 253/256，反例 167/167，新集反例 12/12。开发集 104/104。Rust 库测试 128 项、Clippy 和 Windows Release 构建通过。

- **[第四十二波并列申请与岗位简称](../reports/eval/wave42-refusal.md)** 41-027 和 w34-wind-short 恢复。旧题 393/393，反例 155/155。新集 30/30，反例 12/12，正例首位 17/18。开发集 104/104。Rust 库测试 127 项、Clippy 和 Windows Release 构建通过。见[逐题证据](../reports/eval/wave42-evidence.json)。

- **[第四十一波条件省略与对等原则](../reports/eval/wave41-refusal.md)** 4 道历史误拒和 40-002 恢复，转入补丁 33-008 复验通过。旧题 363/363，含反例 143/143。新冻结集 29/30，含反例 12/12。开发集 103/104。Rust 库测试 125 项、Clippy 和 Windows Release 构建通过。见[逐题证据](../reports/eval/wave41-evidence.json)。

- **[第四十波主体范围与并列禁止](../reports/eval/wave40-refusal.md)** 冻结版恢复 33-003 和 39-021，历史题 328/333，反例 131/131，39-003、015 均恢复首位。新集首轮 29/30，反例 12/12，正例首位 18/18。转入补丁定向复验恢复 33-008，第三十三波 30/32，反例 16/16。补丁通过 Rust 120 项、Clippy 和 Windows Release 构建。见[脱敏证据](../reports/eval/wave40-evidence.json)。

- **[第三十九波法名识别与委托代交](../reports/eval/wave39-refusal.md)** 36-030 因审批措辞被当作第二部法规而遭拒，已补完整判定路径测试。恢复 8 道误拒，历史真实题 297/303，反例 119/119。新集首轮 29/30，长句 5/6，反例 12/12。开发集 103/104。Rust 115 项、Clippy 和 Windows Release 构建通过。见[脱敏证据](../reports/eval/wave39-evidence.json)。


- **[第三十八波跨分句条件与代理](../reports/eval/wave38-refusal.md)** 历史题 261/273，107 道反例全部拒答，12 道重点长句恢复 4 道。新冻结集 28/30，长句 4/6，反例 12/12。冻结版 Rust 111 项、Clippy 和 Release 构建通过。后续 Markdown 条号补丁复跑开发集 103/104，具名题恢复首位，楼层正反例均通过。见[脱敏证据](../reports/eval/wave38-evidence.json)。


- **[第三十七波主张与具体值](../reports/eval/wave37-refusal.md)** 12 道重点误拒恢复 3 道。旧题通过 230/243，反例 95/95。新冻结集首轮 27/30，长句 3/6，其余四组各 6/6。冻结版 Rust 107 项、Clippy、Release 构建通过。后续楼层补丁通过 6 项定向单测及构建，第三十二波开发集 20/21，旧 3 道误放均拦截。见[脱敏证据](../reports/eval/wave37-evidence.json)。


- **[第三十六波证据解析与引用](../reports/eval/wave36-refusal.md)** 213 道旧题通过 203 道，83 道反例全拒。恢复第三十五波 5 道误拒，其中 2 道长句、2 道引用、1 道开放问。新冻结集 24/30，主体错配和动作错配各拒答 6/6，引用与开放问各 6/6，长句 0/6 且目标均列首位。旧开发集仍有三道语义相似度误放。Rust 105 项通过，Python 105 项通过、3 项跳过，格式、Clippy 和 Windows Release CLI 构建通过。见[脱敏证据](../reports/eval/wave36-evidence.json)。


- **[第三十五波长句与引用](../reports/eval/wave35-refusal.md)** 旧题 169/173，恢复第三十四波 8 道和第三十三波 3 道，67 道反例全拒。新增开发题 16/16，旧开发集新增 1 道主题定位误拒。独立首轮 29/40，错配拒答 16/16、长句 0/8、引用 6/8、开放问 7/8。Rust 101 项通过，Python 105 项通过、3 项跳过，格式与 Clippy 通过。见[脱敏证据](../reports/eval/wave35-evidence.json)。


- **[第三十四波复杂主张证据门槛](../reports/eval/wave34-refusal.md)**：新增同句正文检查。141 道历史题中通过 134 道，既有 12 道错配误放全部拦截，新增 7 道口语支持题误拒。虚构开发集 19/20，较旧版新增拦截 8 道错配，新增 1 道主体限定省略题误拒。独立 32 题的错配拒答 16/16、开放问充分 8/8、长句支持题充分 0/8，16 道有依据题的目标均列首位。Rust 96 项通过，格式及 Clippy 通过，Python 105 项通过、3 项跳过。见[脱敏证据](../reports/eval/wave34-evidence.json)。


- **[第三十三波主体与动作回归](../reports/eval/wave33-refusal.md)**：修复已有开发集两道错配误放，新虚构集 15/15，真实语料回归 109/109。独立 32 题正例充分 16/16，错配仅拒答 4/16，与旧版完全一致。93 项 Rust 测试和 Clippy 通过。暂缓 RC 公开发布，待解决长句和复杂主张在解析不足时仍凭高相似度放行的问题。

- **[第三十二波误拒回归](../reports/eval/wave32-regression.md)**：修复楼层查询和“法律适用”法名误识别。原开发集 15/15 正例、17/17 拒答，历史五法、RC1 和第三十一波回归共 109 道正负例证据判定通过，冻结题目标排序未变。新虚构诊断集仍有七个失败，继续跟踪主体、动作、缺失细节、许可和排序。92 项 Rust 测试与 Clippy 通过。分工、模型选择和用量节省约定已写入 [AGENTS.md](../AGENTS.md)。

- **[第三十一波拒答策略 v4](../reports/eval/wave31-refusal.md)**：在精确命中和语义判断前检查主张方向。开发题拒答 17/17，RC1 回归拒答 15/15、正例充分 30/30。独立冻结集拒答 16/16、正例充分 31/32。保留 `room-open` 和 `q-w31-017` 两个误拒，待开发样本复现及专业复核。引擎及应用测试 86 项通过，Python 105 项通过、3 项跳过。每轮更新约定见 [AGENTS.md](../AGENTS.md)，可复用经验见[开发经验](../docs/development-lessons.md)。

- **[RC1 准备与阻断项](../reports/acceptance/rc1-readiness.md)**：三平台社区包及随包声明、版本化 SBOM 和短时性能验收通过。Windows 从哈希版升级到 BGE 版再回滚通过。新冻结集含 15 部法、45 道题，30 道有答案题全部在前三位命中，安全拒答 12/15。阻断公开发布的三道反向主张题见[复核单](../reports/eval/rc1-review.md)。外部法律复核及资源再分发审批未完成。

- **[三平台远端复验](../reports/acceptance/community-release-0.1.0-community.3.md)**：运行 `50739804917` 的三平台模型指纹一致，五个包摘要和四份 Linux 签名验证通过。Windows 远端 ZIP 在本机隔离配置下复测通过。

- **[Windows BGE/ORT 实测](../reports/acceptance/windows-bge-community.3.json)**：社区工作流启用 FastEmbed worker，打包固定版本的 BGE-small-zh-v1.5 和 ORT 1.31.0。Windows x64 本机隔离配置下验证了建索引、向量命中、备份恢复后重建、GPUI 启动与单实例；精简包在兼容模式通过，在要求 BGE 时按预期被拒绝。

- **[社区预览版工程验收](../reports/acceptance/community-release-0.1.0-community.2.md)**：手动运行 `50705991576` 三平台通过，下载的五个包均与 SHA-256 校验文件一致。Linux 四份分离签名全部验签通过，macOS 包含 BGE/ORT 且通过 GPUI 运行测试，Windows 便携包仍使用本地哈希检索。

- **故障验收**：新增 6 个真实子进程/崩溃/租约场景，`lawkb-engine` 39 个测试通过；见 `reports/acceptance/fault-acceptance.md`。
- **语料导入**：新增 `lawkb import-corpus`，可选导入用户本地 `china-laws` Markdown/frontmatter 树并整批只发布一次索引；未打包上游法规全文，并记录上游两层授权边界；见 `docs/china-laws-corpus-import.md`。
- **内嵌模型**：Windows GNU 下开启 `embedded-llama` 已通过编译、clippy、16 个 worker 测试，并用 Apache-2.0 的 SmolLM2-135M Q4_K_M GGUF 完成真实流式生成烟测；见 `reports/acceptance/embedded-llama-smoke.md`。
- **远端模型**：真实 DeepSeek OpenAI-compatible 请求在显式同意后完成流式中文草稿和来源清单；无同意路径以非零退出拒绝；见 `reports/acceptance/deepseek-http-smoke.md`。
- **检索硬过滤**：SQLite v4 与 LanceDB generation 同步保存并过滤 `source_kind/source_id/jurisdiction/tags`，CLI 支持 include/exclude；合成验收 top-5 过滤违规 `7 → 0`，acceptance MRR `0.625 → 0.708`，见 `reports/eval/synthetic-filtered-baseline-summary.md`。
- **真实中文语义嵌入**：`BAAI/bge-small-zh-v1.5` / Qdrant MIT ONNX 包（固定 revision 与 SHA-256）已通过 worker 批量嵌入、512 维 generation 指纹和两条口语改写烟测；默认构建不链接 ONNX，模型缺失/指纹不一致时显式降级为 BM25；见 `reports/acceptance/real-embedding-smoke.md`。
- **离线 DOCX/HTML 解析**：managed worker 安全提取段落、标题、换行和表格文本，原文件字节继续作为 SHA-256 权威对象；拒绝损坏包、压缩炸弹、路径穿越和超限输入。`docling.rs` 因依赖膨胀被本轮最小方案否决，PDF/OCR 仍明确未完成；见 `reports/acceptance/document-parsing-smoke.md`。
- **PDF 文本层**：worker 内纯 Rust `pdf-extract` 解析文本层/ToUnicode，保留原 PDF 为权威对象，限制对象/页/流解压/字符数并捕获解析 panic；加密、损坏、无文本层与不支持 filter 均明确失败，未实现 OCR；见 `reports/acceptance/pdf-text-smoke.md`。
- **真实法规开发评测**：新增 `tools/run_real_corpus_eval.py` 与 12 条不复制法规正文的查询清单；4 部国家法律、1834 块烟测中，BGE MRR `0.939`（hash `0.818`）、Hit@3/5 `1.0`，过滤违规 `0`，但无答案成功 `0`、BGE 冷启动 P95 `4.19s`，仍不是发布验收集；见 `docs/real-corpus-evaluation.md`。
- **桌面嵌入与过滤**：GPUI 桌面支持本地 embedding pack 路径、模型指纹不匹配重建提示、jurisdiction/source/tag include-exclude 过滤；错误 pack 不破坏原会话；桌面 11 项测试与 GPUI check/clippy 通过。
- **离线发行打包**：Windows 便携包脚本生成 `release-manifest.json`、SHA-256 列表、许可/第三方声明与独立校验脚本；默认包不含模型/ORT，合成测试覆盖篡改、未声明模型、BGE/ONNX 与 GGUF/runtime 可选包。仍为 unsigned development package。
- **原生桌面 CI**：新增 `desktop-native-ci` 三平台 GPUI build matrix 和跨平台 package smoke workflow；`e6a7459` 的 Ubuntu/macOS/Windows `core-ci`、三平台原生 GPUI build 与 Windows/Linux/macOS `package-smoke` 已全部成功。
- **证据门槛与拒答校准**：BGE 阈值仅用 tuning/development 数据冻结为 cosine `0.605`；19/19 answerable sufficient、4/4 无答案安全拒绝。一次性冻结 synthetic acceptance 为 MRR `0.889`、top-5 违规 `0`、安全拒绝 `2/2`，但 answerable sufficient 仅 `2/6`，因此门槛仍未关闭；见 `reports/eval/evidence-calibration-summary.md`。
- **证据覆盖扩展与最终真实 holdout**：exact 匹配容忍版次括号尾注，BGE calibrated hybrid 增加确定性强文本重叠回退（过滤泛词/虚词）；tuning/development 保持 19/19 answerable sufficient、4/4 安全拒绝。synthetic acceptance 首次 2/6 后因规则扩展，后续 6/6 重跑标为 post-hoc exploratory，不作为干净 holdout。独立五法 16 查询真实 frozen holdout 在最终规则下仅运行一次：BGE MRR `0.958333`、Hit@5 `1.0`、answerable sufficient `12/12`、safe refusal `4/4`；hash MRR `0.875`、safe refusal `3/4`；strict empty 仍 `0/4`，冷启动 P95 BGE `3.91s` / hash `0.25s`；见 `reports/eval/china-laws-acceptance-finalrule-summary.md`。冻结查询 checksum 已规范为 LF canonical，Windows CRLF 检出不再误报篡改。
- **跨平台离线打包**：新增 Python 打包/校验器，支持 Windows ZIP、Linux/macOS tar.gz、三平台 ONNX Runtime 文件名、可选 BGE/GGUF 资源、路径/哈希/symlink 校验、`--require-signed/notarized` fail-closed 与外部签名/公证 hook；三平台 package fixture 测试通过，未使用真实证书。见 `docs/offline-packaging.md`。
- **开源治理**：仓库已设为 Public，项目代码/文档采用 MIT；GitHub About 与 12 个 topics 已配置。上游法规文本、模型权重与第三方运行库保持各自许可。
- **更大真实 frozen holdout**：新增 10 部独立有效法律、2293 块、35 查询（25 可回答、10 无答案/对抗）；hash MRR `0.846667`、Hit@5 `0.96`、安全拒绝 `2/10`；BGE MRR `0.853333`、Hit@5 `1.0`、可回答 sufficient `25/25`、安全拒绝 `5/10`、过滤违规 `0`。BGE 不再全面胜出且仍有 5 个假阳性，拒答门槛明确未关闭；见 `reports/eval/china-laws-large-holdout-summary.md`。
- **长驻 worker BGE 性能**：5 法/465 块、16 查询 ×10、2 轮 warmup 共 160 样本；open+spawn 约1.33s、冷索引17.16s、首查333ms、warm P50 `239ms`、P95 `366ms`、P99 `422ms`，workspace/index 约6.45/1.47MB。仍为 Windows debug worker 的桌面近似，不是 release profile、GPUI 端到端或三平台 P95；见 `reports/acceptance/desktop-steady-bge.md`。
- **三平台 Release artifact workflow**：首次 dispatch 暴露 Windows/macOS 超过60分钟上限；将 timeout 提高到180分钟后复验 run `50423495796` 全绿：Linux `3m39s`（暖缓存）、Windows `68m04s`、macOS `83m12s`，分别产出约220.1/189.3/186.0MiB unsigned release artifact（含 archive、SHA-256 sidecar 与 manifest）。尚无证书签名/公证或安装器；见 `reports/acceptance/release-artifacts-ci-smoke.md`。
- **下载件完整性与 Windows release CLI 烟测**：使用新增 `tools/verify_release_artifact.py` 重新验收 run `50423495796` 的三个真实 GitHub Actions 下载件；outer API digest/size、inner `.sha256`、上传 manifest 与包内 manifest 字节一致性、全部声明文件哈希、archive 路径/链接/加密成员和无未声明模型检查均通过。三包里 Linux/Windows 为 x86_64、macOS 为 arm64，各含 8 个文件且未带 BGE/ORT/GGUF；Windows 解压后的 release `lawkb-cli.exe` + 邻接 worker 完成 init、导入索引、检索、备份、恢复、重建和再次检索 7 步真实烟测。Linux/macOS 仅做结构/哈希验证，三包仍未签名/公证；见 `reports/acceptance/ci-release-artifact-acceptance.md`。
- **Release-profile BGE 常驻 worker**：在 Windows x86_64 上构建 release worker/example，三次独立冷工作区、每次 5 法/465 块/160 warm samples；三次中位 P50 `116.328ms`、P95 `314.224ms`、P99 `441.241ms`，P95 范围 `237.680–479.362ms`，cold index 中位 `19.238s`。相较 debug 基线中位 P50 降约 51%、P95 降约 14%，但 P99 高约 5% 且尾部随主机活动波动；报告没有把最佳一轮当保证。仍是一台 Windows 主机、5 法小集、CLI/应用门面近似，不含 GPUI 渲染、RAM 或三平台 P95；见 `reports/acceptance/desktop-steady-bge-release.md`。
- **拒答策略 v2 与新独立冻结 holdout**：只在 tuning/development 与新增对抗开发探针上设计分层证据门：未解析法名/条号、纯泛词、辖区和极性冲突先 fail-closed；校准 dense 高置信可放行，边界 dense 需强文本支持，lexical-only/未校准路径需确定性显著文本证据。规则冻结后新取 12 部与旧 5/10 法不重叠的有效国家法律、1416 块、36 查询（24 可回答、12 对抗/无答案）并只运行一次：Hash `24/24` 可回答 sufficient、`12/12` 安全拒绝、MRR `0.861111`、Hit@5 `0.958333`；BGE `24/24`、`12/12`、MRR `0.888889`、Hit@5 `1.0`、过滤违规 `0`。安全拒绝继续保留候选供人工检查而阻断生成，strict empty 仍为 `0/12`；旧十法 holdout 的 v1 失败只作历史动机，未用于调参或重跑；见 `reports/eval/china-laws-refusal-v2-holdout-summary.md`。
- **可配置拒答调优（app 发布资源）**：拒答 v2 的阈值、margin、覆盖率、标题规则、泛词/停用词、辖区别名与极性词表统一外置到 `config/evidence-policy.json`；内置默认与该文件同源，避免双重维护。配置使用严格 schema/边界/重复项校验，默认指纹为 `sha256:ac5d921d943ebacc142c22928b3a48b5e109159469de82616097e5e31e8f791c`；显式 `--evidence-policy`/`LAWKB_EVIDENCE_POLICY`、可执行文件旁或包内 `config/evidence-policy.json` 可运行期覆盖，非法/缺失的显式文件 fail-closed，外部来源在搜索 notices 记录 id/指纹/路径。策略只影响证据门，不改变索引 generation；dense 阈值覆盖只对已校准模型生效，hash 不能被配置伪装成 calibrated。便携包将配置列为 required `configuration` component 并校验大小/SHA-256，升级整包替换；它不是用户设置，桌面不热监听但重启即可生效。117 项 Rust、48 项 Python、GPUI check、fmt/clippy、Windows 打包与显式/包内/非法配置 smoke 通过；未重复运行已观察过的 frozen holdout；见 `docs/evidence-policy-config.md`。
- **Windows x64 自签名语义验收包（排序、拒答界面与单实例唤醒版）**：本地 release 构建 CLI、`fastembed-embeddings` worker、GPUI desktop，打包真实 BGE-small ONNX（94,781,076 bytes）与 ONNX Runtime 1.31.0（17,253,176 bytes），CLI/桌面自动发现包内模型。启动问题依次由 `72f1ec7`（GUI 子系统）、`da97b3d`（微软 FXC 生成 DXBC，DXC 的 DXIL 会让 D3D11 `E_INVALIDARG`）和 `b308d1a`（居中 `1200×800`、最小 `760×520`、根页面滚动）修复；`ec90fff` 用 `CREATE_NO_WINDOW` 消除 worker 黑窗、结果区设 `520px` 最小高度、单实例 OS 锁。`44ee846` 追加：BM25 仅对通用法律缩写/法定措辞做词法扩展（电商→电子商务、兴趣推荐→兴趣爱好/消费习惯、非个性化选项→不针对其个人特征的选项），完整五法与两法小型工作区均把电子商务法第十八条排第 1，其余四条回归首条保持；桌面 insufficient 时只显示拒答面板并隐藏候选/原文，真实 driver 查询火星噪声得到零候选按钮；Windows 第二实例读取首实例 PID，恢复并短暂置顶、BringWindowToTop/SetForegroundWindow 唤醒首窗口后退出，driver 与最终签名包均记录 `existing desktop activation requested`。真实 GPUI driver 已自动跑通打开/导入/搜索/滚动/结果 1 加载第十八条/创建笔记，最终 CLI 导入五法 465 块、有效/拒答/备份恢复重建均通过。最终 ZIP 为 313,989,622 bytes、SHA-256 `9aa6f88a6f1414c75c74c9fec2e1ca7b7572db1100142edd88288641977bdb04`；PowerShell/Python 双 verifier、Authenticode 自签名及 Rust/Python 测试通过。证书为 `CN=LawKB Local Acceptance`、thumbprint `BAA5C6958FB91A275C27162334178B625E48080F`；仍待正式 CA/安装器/clean-machine；见 `reports/acceptance/windows-x64-selfsigned-acceptance-0.1.0-acceptance.1.md`。
- **桌面路径选择器与备份恢复 UI**：工作区/embedding pack/导入增加原生路径选择；导入选择后校验 `.md/.txt`；新增备份与恢复面板，备份/恢复写入唯一新目录，恢复自动打开新工作区并重建 BGE 索引，拒绝把恢复目标放入当前活动工作区，失败保持原会话，原工作区保留。真实 driver 完成打开/导入/创建备份（159,744 bytes、1 object、完整 SHA）及第二次启动恢复/重建（generation `f5398234-86f3-5c43-b10e-db4f3de2705e`）/搜索 2 hits；Windows 原生模态对话框本身无法被 GPUI driver 自动点选，按钮存在/可选路径/输入校验由 driver 与单测覆盖；见 `reports/acceptance/desktop-pickers-backup-smoke.md`。
- **Windows NSIS 自签名 per-user 安装器**：`scripts/build-windows-installer.ps1` + `.nsi` 从已验证的签名 package 生成真实安装器 `lawkb-v0.1.0-acceptance.1-windows-x64-setup.exe`（311,438,832 bytes、SHA-256 `24f6c263e61ee6f5b34487a65eec1179475ffc8b4b9099f66cb0dcb883a0fa00`）；包含开始菜单/桌面快捷方式、HKCU 卸载项、`/S /D=` 静默安装、升级仅替换专用 app 子目录。实际静默安装/安装后 9 components+17 files+12 artifacts 校验/desktop `GPUI window opened`/第二实例唤醒/静默卸载/workspace sentinel 保留全通过；自签名无时间戳，uninstaller 未单独签名，尚非生产 CA 或 clean-VM；见 `reports/acceptance/windows-installer-selfsigned-smoke.md`。
- **排序 alias 回归与新的独立 8 法 holdout**：旧五法只作 post-change regression，BGE MRR/Hit@1/Hit@5 达 `1.0/1.0/1.0`、可答 `12/12`、安全拒答 `4/4`；Hash MRR `0.916667`、Hit@5 `1.0`、可答 `12/12`、安全拒答 `4/4`。随后在新上游 revision `2b6c33a7` 取与旧 5/10/12 法不重叠的 8 部有效法律、40 查询（30 可答、10 对抗）冻结并各运行一次：Hash MRR `0.811111`、Hit@5 `0.866667`、可答 `28/30`、安全拒答 `8/10`；BGE MRR `0.827778`、Hit@5 `0.9`、可答 `29/30`、安全拒答 `8/10`。暴露新法口语/定义问法漏召回及两个火星场景假阳性，未用该 holdout 回写调参，明确成为正式发布阻断；见 `reports/eval/ranking-regression-v1-summary.md`。
- **拒答/检索泛化 v3 与全新独立 holdout**：`6e64e92` 将 impossible/extraterrestrial/fictional 场景词表纳入 app-owned evidence policy（旧 JSON 缺字段继承安全默认、可配置校验），在 exact/dense 捷径前 fail-closed；BM25-only 增加通用枚举问法到“有下列情形/行为之一”的扩展，dense 原查询不变。独立 dev 8 法/42 查询上 Hash/BGE 可答 `32/32`、安全拒答 `10/10`；规则冻结后全新未见 8 法/34 查询 holdout 各一次：Hash MRR `0.916667`、Hit@1 `0.875`、Hit@5 `1.0`、可答 `24/24`、拒答 `10/10`；BGE MRR `0.972222`、Hit@1 `0.958333`、Hit@5 `1.0`、可答 `24/24`、拒答 `10/10`。旧已观察 ranking 集只作回归：BGE/Hash 安全拒答均从 `8/10→10/10`、BGE 可答 `30/30`，两个旧火星假阳性关闭；策略内容指纹 `08b805a21682bfd74c5edbec018d6583ad093223352dd0f5c6caed2e861f54d9`。仍为项目自编 smoke/acceptance，未替代法律专家复核；见 `reports/eval/refusal-v3-generalization-summary.md`。
- **macOS 自签名真实 CI**：新增临时 keychain 生成 RSA-3072/SHA-256 codeSigning 身份、`codesign/--verify --strict` 三 Mach-O、公钥 DER/脱敏证据、manifest/verifier selfsigned local-acceptance 字段，私钥/P12/keychain 不入包，production mode拒绝自签。Windows 本地完成 54 Python 测试/mock；真实 `macos-latest` workflow run `50476132796` 全绿（修复 runner 标签和临时 keychain search-list 后），实际完成三 Mach-O 签名/校验/打包/无私钥检查；尚无 Apple Developer ID/公证/`.app`/DMG/clean-Mac BGE 启动，不宣称 Gatekeeper 公共信任；见 `reports/acceptance/macos-self-signed-packaging.md`。
- **最终 Windows v3 自签名包与 NSIS 重打**：合并桌面路径选择/备份恢复 UI、v3 policy 与 installer 默认证书参数修复后，最终便携 ZIP 314,010,003 bytes、SHA-256 `401c14a5b57e85eed3c4261bbddada6a6123a93ab2972c8f6026200ae43839c7`，内建 BGE/ORT/config，PowerShell/Python verifier通过；包内 CLI实测电商问题第十八条首位、两个火星场景返回 impossible-scenario insufficient。对应 NSIS 安装器 311,465,304 bytes、SHA-256 `e6b6f41e93f1acf96e09f10a6cbab87133728b94679bab598b84baf7368f2b73`、payload tree `f38acd29…`；无显式 thumbprint 自签、静默安装、安装后 9 components/17 files/12 artifacts 验证、desktop `GPUI window opened`、静默卸载与 sentinel 保留均实测通过；仍为 self-signed 无时间戳，未 clean-VM/正式 CA。
- **Windows clean-profile 安装验收**：新增 `scripts/test-windows-clean-profile.ps1` 与原生 Win32 窗口/PE 探针，创建隔离 `USERPROFILE/APPDATA/LOCALAPPDATA/TEMP` 和仅系统目录的 PATH，断言 `cargo/rustc/fxc/python/git` 对子进程不可见；使用现有 311 MB NSIS 安装器完成静默安装、payload 验证、无 override 自动发现 BGE/ORT/worker、5 块中文权威导入、BGE hybrid 搜索、备份/恢复/重建、真实 GPUI 窗口、第二实例退出并请求激活首实例、20ms 探针未观察到 CLI/worker/desktop 可见 console window、静默卸载后 sentinel 与隔离工作区保留。机器证据 9 项全通过；这是构建机 clean-profile + 临时真实 HKCU 卸载键验收，不是 clean Windows VM，也未替代正式 CA 签名；见 `reports/acceptance/windows-clean-machine-smoke.md`。
- **macOS 标准 `.app` 与未公证 DMG 自签名**：`scripts/package-macos-self-signed.sh` 在 portable tar.gz 之外组装 `LawKB.app`（三 Mach-O + `libonnxruntime.dylib`、`Info.plist`、`Contents/Resources/config` 与嵌入 pack），逐 Mach-O 和整个 bundle 签名并 `codesign --verify --deep --strict`；`hdiutil` 制作未公证 UDZO DMG，挂载后复验 bundle tree 与签名。真实 `macos-latest` arm64 run `50483211351` 全绿，bundle tree `8ecbd36e…`、4 个已签名 Mach-O、Authority `LawKB Local Acceptance`、`notarized=false/timestamped=false/full_chain_trusted=false`，production mode 继续拒绝自签。runner 使用真实 Mach-O fixtures 与合成 embedding pack 验证打包/签名机制，不等同于 clean-Mac 上完整 GPUI+BGE 启动，也未做 Developer ID/公证；见 `reports/acceptance/macos-self-signed-packaging.md`。
- **Linux x64 官方包与真实 Ubuntu runner smoke**：`scripts/package-linux-official.sh` 产出便携 tar.gz 与 unsigned `.deb`，包内为 release CLI、BGE-enabled worker、GPUI desktop、hash-pinned BGE/ONNX Runtime、app-owned policy 与 verifier。Ubuntu x64 run `50480383132` 全绿：tar.gz 298,128,217 bytes/SHA-256 `9be9f096…`，deb 201,060,646 bytes/SHA-256 `dc0b2c55…`，8 components/16 files/11 artifacts；最小 PATH 且无 runtime/model/worker override 时完成 5 块导入、BGE `512` 维 hybrid 搜索、权威原文、备份恢复重建；Xvfb + software Vulkan 下日志 `GPUI window opened`，第二实例退出 0 并记录已有实例，Linux 置顶激活仍不可用而不虚报；deb 尚未经 root 安装/升级/卸载事务，未签名/clean-VM/物理 GPU 验收；见 `docs/linux-packaging.md` 与 `reports/acceptance/linux-official-package.md`。
- **可复现 CycloneDX SBOM 与发行资料基线**：`tools/generate_sbom.py` 从 `cargo metadata --locked --offline` 生成确定性 CycloneDX 1.5 `release/sbom.cdx.json`（650 个 Cargo 组件、许可证表达式、来源/校验和/依赖边、内容派生 UUID），三平台 core CI 以 `--check` 防漂移并规范化 Windows CRLF；`docs/sbom-and-licenses.md` 明确其不覆盖 ONNX Runtime/BGE/GGUF/系统运行库，需由平台 manifest 补全。新增 acceptance release notes、更新的限制/回退与发行清单记录各平台真实边界；仍不替代最终签名发行与再分发法律审批。
- **社区签名政策闭合**：`tools/release_policy.py` 固化 `community-self-signed-v1`：Windows 公共发行物只允许 portable ZIP，NSIS/Authenticode 不再是发布门禁；macOS 自签状态升级为 `self-signed-community-release`，继续校验每 Mach-O/整个 bundle 的 codesign、证书与证据且不要求公证；Linux 新增临时 RSA-3072 OpenPGP 密钥、tar.gz/deb/`SHA256SUMS`/证据 detached `.asc`、公钥和全新 keyring 复验，私钥不落盘发布。`verify_release_package.py` 新增 `--mode community` 按平台强制策略，`--mode release` 仅保留 clean-machine、评测、许可与回退等非签名门禁；legacy `release-packages.yml` 不再由 tag 触发，新 `community-release.yml` 组装三平台政策产物并发布。
- **社区发布 artifact 复核与 Linux 签名修复**：重新下载 run `50491579814` 三平台 artifact 复核大小/SHA-256/解包策略：Windows portable ZIP 210,164,066 bytes、SHA-256 `a1d744c7…`，解包 `--mode community` 通过且无 NSIS；macOS tar.gz 192,063,231 bytes、DMG 215,051,019 bytes，三个 Mach-O 自签/deep strict/挂载复验通过；Linux tar.gz 298,127,777 bytes、deb 201,169,006 bytes、sidecar 匹配。复核发现 signer 将三个 `.asc` 写到 `dist/` 根而 workflow 只上传 `dist/signing/*`，导致该手动 run 的 Linux artifact 缺 tar/deb/evidence 的 detached signature；修复 `15344fd` 将四个 `.asc` 统一写入上传目录，修复版 Linux official run `50641696779` 全绿。报告见 `reports/acceptance/community-release-0.1.0-community.1.md`。
- **Windows hosted portable smoke**：`community-release.yml` Windows job 接入 `scripts/test-windows-portable-community.ps1`；真实 `windows-latest` run `50642723830` 的 Windows job 成功，解包实际 ZIP 后完成 PowerShell/Python community verifier、隔离 profile/PATH、CLI init/5 块中文导入/hash fallback 检索/原文/备份恢复重建、真实 GPUI 窗口、第二实例退出 0/激活请求及 0 个可见 console window。ZIP 210,164,060 bytes、SHA-256 `587dac65…`，不含 BGE/ORT，明确验证的是无模型 fallback。见 `reports/acceptance/windows-portable-community-smoke.md`。
- **macOS 真实 BGE+ORT+GPUI 运行验收**：run `50642670678` 在 hosted arm64 干净 runner 编译真实 release CLI、`fastembed-embeddings` worker、GPUI desktop；hash-pinned BGE 与 ONNX Runtime 1.31.0 arm64 dylib 进入自签 tar.gz/app/DMG。community verifier 接受 10 components/18 files/13 artifacts，三个 Mach-O 与 bundle 自签/deep strict/DMG 挂载复验通过；隔离 CLI 自动发现 BGE/ORT，完成 hybrid/sufficient/原文/备份恢复重建；打包 app 日志 `GPUI window opened`，第二实例退出 0并记录 activation unavailable。资源准备、自签 app/DMG 与运行 smoke 已同步接入 `community-release.yml` 的 macOS tag job，独立 runtime workflow 改为 feature/manual-only。尚无 macOS focus restoration/physical GPU 性能或最终 BGE 再分发审批；见 `reports/acceptance/macos-community-runtime.md`。
- **Linux OpenPGP 与 `.deb` 生命周期**：新增 `verify_linux_community_release.py` 在新 keyring 验证四个 detached `.asc`/fingerprint/公钥与 artifact 哈希，并仅在 `GITHUB_ACTIONS=true` + 显式 flag 的 ephemeral runner 执行 root 安装：`apt-get` 安装 `.deb`、验证 `/usr/bin`/desktop entry/`/usr/lib/lawkb`、运行安装后 CLI+BGE hybrid/备份恢复、`dpkg -r` 卸载并确认系统残留为空和用户 sentinel 保留。目标 job run `50643239705` 成功（整体 workflow 因无关 macOS package-smoke job 为 cancelled，证据 artifact 已上传）；修复版完整 run `50641696779` 及 lifecycle 步骤全绿。同版本升级/降级、物理 GPU/窗口置顶仍待补；见 `reports/acceptance/linux-deb-lifecycle-signing.md`。

本波在不恢复公共 CA/Apple Developer ID/notarization 要求的前提下，补上了 Windows hosted clean-runner portable、macOS hosted clean-runner 真实 BGE+ORT+GPUI、Linux OpenPGP 与 root `.deb` 生命周期证据，并由真实 artifact 复核发现、修复 Linux detached signature 上传遗漏。仍不整体上调部分完成节点：Linux 物理 GPU/窗口置顶与非 Windows focus restore、跨版本 `.deb` 升级/降级、三平台性能/故障矩阵、专家复核、最终模型/运行库再分发审批和正式回滚演练尚未闭合；下一次社区 tag 必须使用修复后的签名上传路径重新生成 artifact。

### 已完成：31 / 38

| ID | 交付证据 |
|---|---|
| FND-01 | 六包 workspace、自动依赖方向检查、GitHub core-ci workflow |
| FND-02 | Contract v1、序列化模型、统一错误与 fake 路径 |
| VAL-01 | 16 条合成查询、tuning/acceptance 划分、来源声明 |
| VAL-02 | 锁定 LanceDB 0.42.1；真实 FTS+向量+RRF 与代际验证 |
| FND-03 | SQLite schema、v1→v2 迁移、约束和备份恢复测试 |
| AUTH-01 | 工作区双 writer 拒绝、Windows 锁错误映射、SHA-256 原子对象、持久化任务生命周期/中断恢复 |
| ING-01 | 版本化 JSONL worker、超时/取消、真实子进程和恢复测试 |
| ING-04 | import_and_index 原子权威导入→候选 generation→发布；失败保留 Pending，resume 幂等恢复 |
| AUTH-02 | source/work/version、确定性 ID、导入幂等、来源冲突 |
| AUTH-03 | 不可变笔记修订、legal-unit 锚点、引文消歧、待复核 |
| AUTH-04 | 墓碑、恢复、权威引用检查和共享对象安全回收 |
| GEN-01 | 持久化 building/verified 候选代际、固定修订、失败不切换与幂等重试 |
| GEN-03 | building→verified→active→retired/failed、幂等恢复、租约、安全 GC；6 个故障注入测试 |
| GEN-02 | 行数/ID 校验、唯一 active、显式 Lance 版本读取、旧代际退役 |
| RET-01 | LanceDB 代际表、BM25 ngram、向量列、固定版本打开 |
| RET-02 | 混合检索、内置 RRF、去重、稳定排序和 explain |
| RET-03 | 条号/简称规范化、歧义、as_of、效力日期过滤 |
| RET-04 | 嵌入失败/显式 lexical-only 时真实 BM25-only、无 RRF 分、证据不足可解释门槛 |
| BAK-01 | 权威目录备份、校验、暂存恢复、恢复后强制重建 |
| EVA-01 | CLI 夹具运行器、稳定 JSONL 结果、分组指标报告 |
| EVA-02 | 合成验收集已运行并归档；结论为基线未达发布门槛，非“功能通过” |
| APP-01 | KbApp 深接口不再暴露 Workspace/HTTP backend；公共契约测试与测试注入 seam |
| CLI-01 | init/import/status/show、JSON 输出、退出码 |
| UI-01 | GPUI 外壳、presenter、真实 managed service；DXC 下完整构建并启动 |
| MOD-02 | 安全 OpenAI-compatible HTTP/SSE、超时/取消/脱敏测试 |
| MOD-03 | 同意门、不可信证据包装、流式回答、来源成员边界 |
| CLI-02 | hybrid/exact 搜索、index、ask、backup/restore 接线 |
| MOD-01 | OS keyring / 内存 credential seam、非敏感模型 profile、CLI 凭据管理 |
| UI-02 | GPUI 工作区/导入/搜索/阅读，以及笔记创建、修订、锚点与待复核显示 |
| UI-03 | GPUI 维护面板、代际/租约/pending/复核展示、恢复与安全清理操作 |
| UI-04 | GPUI 模型设置/同意、流式草稿、独立来源、无效引用与失败恢复；DXC 下构建/启动 |

### 部分完成：7 / 38

| ID | 已有 | 尚缺 |
|---|---|---|
| VAL-03 | hashing baseline、BGE 中文 MIT 模型包、fastembed/ORT、真实 worker 烟测、五法/十法/拒答 v2 十二法多套 holdout、新增 RC1 十五法冻结集及三平台模型包实测 | 改进长句主张覆盖与相似度放行边界，补做新的独立验证、法律专家评审、布局/OCR、最终发行许可确认 |
| ING-02 | plain text/Markdown 层级解析；worker 内 DOCX/HTML/PDF 文本层提取、表格文本、原字节保留与解压安全边界已验证 | OCR/复杂 PDF 布局、完整父子结构、桌面文件选择、人工修正 UI |
| ING-03 | 256 维 hashing fallback；真实 BGE worker 批量嵌入、模型指纹、取消/失败处理、不匹配降级、多套真实 holdout；debug warm P95 `366ms`，Windows release 三次中位 P50/P95/P99 `116/314/441ms` 已验证 | 代表性验收规模、三平台 release 热态 P50/P95/P99、完整 GPUI 端到端与运行时模型包验收 |
| EMB-01 | 默认关闭的 feature、generate 协议/manifest、取消与 16 个 worker 测试；Windows GNU 特性编译/clippy/真实 GGUF 流式烟测已通过 | MSVC/macOS/Linux 原生验证、通用 chat template、发布包体与取消/崩溃跨平台矩阵；默认发行仍不启用 |
| REL-01 | 社区三平台策略闭合并真实 runner 验证：Windows hosted portable ZIP 完成 CLI/备份/GPUI/第二实例/无 console smoke；macOS hosted 真实 release 完成 BGE/ORT 自动发现、hybrid/备份恢复、自签 app/DMG 与 GPUI 窗口；Linux 完成四签名新 keyring 验证、root 安装、安装后 BGE smoke、卸载清理与 sentinel 保留；artifact 复核发现并修复 Linux `.asc` 上传遗漏 | 修复版重新生成的社区 tag artifact；Linux 物理 GPU/窗口置顶；macOS focus restore 与物理 GPU；完整 clean-machine/故障/回滚矩阵、自动更新与最终模型/运行库再分发审批（公共 CA/公证不再要求） |
| REL-02 | 单元/协议/备份/隐私/故障测试通过；拒答 v2 新独立冻结集 BGE/Hash 均 answerable `24/24`、safe refusal `12/12`；Windows release 三次中位 warm P50/P95 `116/314ms` 且 fingerprint/结果计数一致；RC1 三平台 CLI 冷启动与 GPUI 短时采样通过，v4 回归拒答 15/15、独立冻结拒答 16/16 | 复核误拒与独立法律专家评审、完整 GPUI 与三平台 release P95/RAM、断电/文件系统与 clean-machine 故障矩阵、最终归档；strict empty 为 `0/12`（safe refusal 才阻断生成） |
| REL-03 | 用户指南、限制/回退、发行检查、社区签名政策和三平台运行验收报告已落地；SBOM 650 Cargo 组件及三平台 CI 防漂移通过；三平台包、运行记录和 Linux 四份分离签名已复核；三平台便携包跨版本同 schema 回滚、RC1 说明草案和三平台随包声明已归档 | 模型/运行库再分发审批、最终发行说明、跨 schema 回滚，打 tag 后复核实际发布附件 |

### 尚未开始：0 / 38

当前清单中已无完全未开始的节点。下一阶段关闭 7 个部分完成节点的缺口：扩大代表性真实 frozen 验收集并引入法律专家复核，补齐三平台 release 性能/RAM/跨版本升级与故障矩阵，完成模型/运行库再分发许可审批，使用修复后的 workflow 重新生成社区 artifact 并执行 tag 发布与最终回滚留痕。

### 已运行但未通过产品门槛的指标

原始基线见 `reports/eval/synthetic-baseline-summary.md`；硬过滤后见 `reports/eval/synthetic-filtered-baseline-summary.md`：acceptance MRR `0.708333`、Hit@1 `0.666667`、Hit@5 `0.833333`、过滤违规 `0`、空查询成功率 `0`。真实法规开发烟测见 `reports/eval/china-laws-development-smoke-summary.md`；五法 16 查询 frozen holdout 见 `reports/eval/china-laws-acceptance-finalrule-summary.md`：BGE MRR `0.958333`、answerable `12/12`、safe refusal `4/4`，hash safe refusal `3/4`。更大的十法 35 查询 frozen holdout 见 `reports/eval/china-laws-large-holdout-summary.md`：BGE MRR `0.853333`、Hit@5 `1.0`、answerable `25/25`，但 safe refusal 只有 `5/10`（hash `2/10`），Hit@1 `0.72` 还略低于 hash `0.76`；这证明 BGE 不是全面胜出且拒答规则仍远未达到发布标准。长驻 worker 160 样本的 warm BGE P95 约 `0.37s`，但仍缺 release profile、三平台与完整桌面端到端证据。

## Ordered Index

- [x] FND-01 工程骨架与依赖方向检查
- [x] FND-02 Contract v1
- [x] VAL-01 法律小样与评测划分
- [x] VAL-02 LanceDB 技术验证
- [~] VAL-03 解析器与离线模型资源验证
- [x] FND-03 SQLite Schema v1 与迁移
- [x] AUTH-01 工作区、锁与不可变对象
- [x] ING-01 Worker 协议与主进程监督
- [~] ING-02 解析器适配与父子结构
- [~] ING-03 本地嵌入任务
- [x] AUTH-02 法律身份、版本与导入幂等
- [x] AUTH-03 笔记修订与稳定锚点
- [x] AUTH-04 墓碑、引用查询与回收
- [x] GEN-01 候选索引代际构建
- [x] GEN-02 校验、发布与固定版本读取
- [x] GEN-03 故障恢复与租约回收
- [x] RET-01 LanceDB 代际索引适配
- [x] RET-02 混合检索与确定性 RRF
- [x] RET-03 精确查找与时效过滤
- [x] RET-04 活动代际配置、降级与模式
- [x] ING-04 导入到候选索引的幂等流水线
- [x] BAK-01 权威快照备份与暂存恢复
- [x] EVA-01 评测运行器与报告
- [x] EVA-02 预留验收集的混合检索结论
- [x] APP-01 `KbApp` 深模块与 fakes
- [x] CLI-01 CLI 初始化、导入与状态
- [x] UI-01 GPUI 外壳与 fake 数据流
- [x] MOD-01 模型配置、凭据引用与外发同意
- [x] MOD-02 OpenAI-compatible HTTP/SSE 适配器
- [x] MOD-03 回答编排与来源成员边界
- [x] UI-02 GPUI 资料、检索、阅读与笔记
- [x] CLI-02 CLI 混合搜索、维护与备份
- [x] UI-03 GPUI 任务、恢复与降级状态
- [x] UI-04 GPUI 模型设置、流式问答与来源
- [~] EMB-01 可选内嵌模型 worker
- [~] REL-01 三平台离线构建与资源包
- [~] REL-02 跨进程、故障、隐私与性能总验收
- [~] REL-03 v0.1 发行说明、限制与回退手册

## Phase 0 — Contracts and Fail-Fast Spikes

### FND-01 工程骨架与依赖方向检查

**Description:** 建立 Cargo workspace、六个包的最小空壳、共享 lint/format/test 入口和依赖方向检查。暂无业务实现。

**Acceptance criteria:**
- [ ] 根清单只声明 workspace 与统一配置，六个包依赖符合架构图；
- [ ] 一条命令能列出/检查禁止依赖，例如 UI 直接依赖 LanceDB；
- [ ] CI 至少运行 `fmt`、`clippy -D warnings`、workspace tests 和依赖检查。

**Verification:**
- [ ] `cargo test --workspace` 与依赖检查通过；
- [ ] 人工确认 `lawkb-engine` 不依赖 GPUI/Clap/worker crate。

**Dependencies:** None.  
**Likely paths:** `Cargo.toml`, member `Cargo.toml`, CI config, dependency-check script.  
**Estimated scope:** M.

### FND-02 Contract v1

**Description:** 定义跨车道稳定的 ID/修订/查询/命中/任务/错误/取消/流事件类型与内存 fake。只含最小行为，不泄漏 SQLite 行或供应商结构。

**Acceptance criteria:**
- [ ] 覆盖 work/version/unit/note revision、索引代际、`pending_index`、`needs_review`、`lexical-only`；
- [ ] 错误可区分无效输入、缺失资源、锁忙、索引不可用、隐私拒绝和 worker 失败；
- [ ] 序列化契约有版本号，结果不包含密钥或数据库实现类型。

**Verification:**
- [ ] 序列化 round-trip、错误映射与 fake 用例通过；
- [ ] Retrieval、Ingest、Client、Models 各一名 agent 评审后冻结 v1。

**Dependencies:** None.  
**Likely paths:** `lawkb-engine/src/model/`, `lawkb-app/src/lib.rs`, contract tests.  
**Estimated scope:** M.

### VAL-01 法律小样与评测划分

**Description:** 收集有来源且可合法用于本地测试的小批法规、案例、个人文书与不合格材料，冻结查询标签及调参/验收划分。

**Acceptance criteria:**
- [ ] 覆盖精确法规/条号、专名、口语化、否定例外、新旧法、法域不符、表格、扫描/损坏、无答案；
- [ ] 每条查询写明期望单元/版本、允许结果和过滤标签；调参集与验收集互不重叠；
- [ ] 测试夹具不提交法院凭据、真实敏感个人信息或无权再分发的材料。

**Verification:**
- [ ] 清单校验脚本确认查询 ID 唯一、标签/划分完整、来源许可有记录；
- [ ] 人工复核至少一次冻结版本和校验和。

**Dependencies:** None.  
**Likely paths:** `tests/fixtures/`, fixture manifest, evaluation query files, source notes.  
**Estimated scope:** M.

### VAL-02 LanceDB 技术验证

**Description:** 在隔离 spike 中验证锁定版本 LanceDB 的本地 FTS/向量/RRF、jieba 资源、过滤、表版本、跨句柄刷新和错误形态。

**Acceptance criteria:**
- [ ] 同一小样能输出 BM25/dense/RRF 名次与 explain，空臂和重复命中可观察；
- [ ] 验证显式打开旧代际能读固定内容，其他进程提交后不会依赖自动刷新误读；
- [ ] 记录可用 Rust API、资源/平台依赖、失败回退和锁定版本。

**Verification:**
- [ ] spike 测试覆盖同过滤、确定性、旧版本读取、索引重建；
- [ ] 报告附命令、版本和输出；不通过则提出内部替换方案。

**Dependencies:** None.  
**Likely paths:** disposable spike crate/example, `docs/spikes/lancedb-report.md`.  
**Estimated scope:** M.

### VAL-03 解析器与离线模型资源验证

**Description:** 用 VAL-01 材料比较 `docling.rs`/退路、固定一个本地嵌入模型并验证 CPU、许可、词典和离线包装。

**Acceptance criteria:**
- [ ] 记录各格式层级、表格、失败类型、内存、吞吐、Windows 构建和取消行为；
- [ ] 选定模型/后端/量化/维度/最大输入及文件哈希，列清全部模型、词典和运行库；
- [ ] 给出默认离线资源清单或明确 `lexical-only` 决定，不留实现时临场选择。

**Verification:**
- [ ] 在断网干净环境完成一次解析、嵌入和资源校验；
- [ ] 许可/再分发核对与基准报告归档。

**Dependencies:** VAL-01（可用临时小样先开始，冻结时改用 VAL-01）。  
**Likely paths:** spike scripts, `docs/spikes/offline-resources.md`, resource manifest prototype.  
**Estimated scope:** M.

### FND-03 SQLite Schema v1 与迁移

**Description:** 落表 work、source mapping、version、representation、object、legal unit、block revision、note/note revision/anchor、tombstone、task、index generation/lease 与关键约束。

**Acceptance criteria:**
- [ ] 唯一/外键/检查约束表达幂等键、唯一 active generation、未知值状态与墓碑；
- [ ] 原文件对象不被行删除级联误删；迁移可空库创建、校验与失败回滚；
- [ ] schema 版本和迁移日志可备份校验。

**Verification:**
- [ ] 空库迁移、重复迁移、约束冲突、回滚测试通过；
- [ ] 与 AUTH/GEN owner 共同确认查询场景不靠无约束扫描。

**Dependencies:** FND-02.  
**Likely paths:** `lawkb-engine/src/store/migrations/`, `store/schema.rs`, migration tests.  
**Estimated scope:** M.

## Checkpoint G0 — Contracts Frozen

- [ ] FND-01/02/03、VAL-01/02/03 全部关闭；
- [ ] 默认混合是否可交付、支持格式和离线资源已决定；
- [ ] 各车道基于同一 Contract/Schema 分支开始实现；
- [ ] 人工评审 spike 证据后批准进入 M1。

## Phase 1 — Authority, Worker and Candidates

### AUTH-01 工作区、锁与不可变对象

**Description:** 实现工作区打开、显式 writer lock、原文件 SHA-256 落盘、临时文件＋原子改名及持久化任务外壳。

**Acceptance criteria:**
- [ ] 两个 writer 不能同时进入；读者可验证锁行为并得到清晰 Busy；
- [ ] 同一字节内容只存一份，写入中断不留可见半对象；
- [ ] 缺失/哈希错误对象报告可定位，不静默修复权威指针。

**Verification:**
- [ ] 并发进程、断写、重复对象、路径迁移测试；
- [ ] 清理仅针对测试创建的临时工作区。

**Dependencies:** FND-02.  
**Likely paths:** `lawkb-engine/src/workspace/`, object store, lock/task tests.  
**Estimated scope:** M.

### ING-01 Worker 协议与主进程监督

**Description:** 实现版本化本机帧、任务 ID、取消/进度/结果、worker 启动与健康；不含业务解析。

**Acceptance criteria:**
- [ ] 版本不匹配明确拒绝；取消和超时不会把迟到结果当成功；
- [ ] worker 被强制终止后主进程可报告、释放句柄并重启，不阻塞 UI/CLI 退出；
- [ ] 管道不监听端口，不把完整敏感正文写普通日志。

**Verification:**
- [ ] echo job 的取消、超时、断管、垃圾帧、版本错、重启测试；
- [ ] 用测试专用任务证明 OOM/崩溃后的幂等重试边界。

**Dependencies:** FND-02.  
**Likely paths:** `lawkb-engine/src/worker_protocol/`, `lawkb-app/src/workers.rs`, `lawkb-worker/src/main.rs`.  
**Estimated scope:** M.

### ING-02 解析器适配与父子结构

**Description:** 按 VAL-03 结论适配解析器，把输出转为 legal unit/block revision 建议并保留父子、页码/段落和来源。

**Acceptance criteria:**
- [ ] 中文法规结构与案例角色形成父条/子块；超长内容分段且返回父级定位；
- [ ] 解析器/模型版本写入结果；失败给出格式明确原因，不覆盖人工修正；
- [ ] v0.1 不支持格式保持原文件可读并可重试。

**Verification:**
- [ ] 冻结小样的结构快照/契约测试、表格、损坏和扫描件测试；
- [ ] 取消后不产生可发布输出。

**Dependencies:** ING-01、VAL-03。  
**Likely paths:** `lawkb-worker/src/jobs/parse/`, `lawkb-engine/src/ingest/normalize/`, parse tests.  
**Estimated scope:** M.

### ING-03 本地嵌入任务

**Description:** 在 worker 加载冻结嵌入模型，按批次处理嵌入子块并返回模型/预处理指纹和向量；支持取消与缺资源错误。

**Acceptance criteria:**
- [ ] 固定资源路径/哈希校验，不联网下载；同一输入/模型产生确定策略下可复现向量；
- [ ] 批次和模型维度验证，迟到/部分结果不提交代际；
- [ ] 模型缺失或损坏与输入过长等错误可区分。

**Verification:**
- [ ] 固定夹具维度/哈希、截断/长文本、取消、缺模型、损坏模型测试；
- [ ] CPU 资源数据补入 VAL-03 报告。

**Dependencies:** ING-01、VAL-03。  
**Likely paths:** `lawkb-worker/src/jobs/embed/`, embedding adapter, model manifest loader.  
**Estimated scope:** M.

### AUTH-02 法律身份、版本与导入幂等

**Description:** 实现 work/version/source mapping 的保守归类、修订关系、来源冲突和重复导入幂等。

**Acceptance criteria:**
- [ ] 相同导入键/表示重试不新增 work/version；同哈希不重复存对象；
- [ ] 同标题不同来源不自动合并；同来源版本键内容变化保留冲突并待确认；
- [ ] 未知法域/日期/效力保持未知，不默认有效。

**Verification:**
- [ ] 重复/并发重试、同标题、同版本冲突、修订关联、共享对象测试；
- [ ] 重启后唯一约束与查询结果一致。

**Dependencies:** FND-03、AUTH-01。  
**Likely paths:** `lawkb-engine/src/identity/`, `store/identity_repo.rs`, identity tests.  
**Estimated scope:** M.

### AUTH-03 笔记修订与稳定锚点

**Description:** 实现不可变 note revision、工作/版本/legal-unit 锚点、短引文和重解析后的确定解析规则。

**Acceptance criteria:**
- [ ] 编辑产生新修订；重解析换块 ID 仍能定位；歧义/消失进入 `needs_review`；
- [ ] 新版本只给迁移建议，不静默迁移；
- [ ] 失锚笔记保留正文、可回收，不冒充有效法条笔记。

**Verification:**
- [ ] 同版本重解析、歧义、版本升级、工作删除、修订历史测试；
- [ ] 删除目标后旧笔记记录仍可恢复/解释。

**Dependencies:** FND-03.  
**Likely paths:** `lawkb-engine/src/identity/notes.rs`, `store/notes_repo.rs`, anchor tests.  
**Estimated scope:** M.

### AUTH-04 墓碑、引用查询与回收

**Description:** 实现范围明确的软删除、墓碑即时过滤、权威引用查询和延迟对象回收。

**Acceptance criteria:**
- [ ] 删除版本不影响共享对象的其他版本；永久清除前检查所有权威/代际/租约引用；
- [ ] 用户可见查询立即隐藏墓碑；清理失败不回滚墓碑；
- [ ] 工作/笔记删除确认语义与备份清单一致。

**Verification:**
- [ ] 共享对象、多版本、候选代际、租约到期、反复删除/恢复测试；
- [ ] 证据查询与删除文件集合做白盒审计。

**Dependencies:** AUTH-02、AUTH-03。  
**Likely paths:** `lawkb-engine/src/identity/delete.rs`, `store/gc_repo.rs`, deletion tests.  
**Estimated scope:** M.

### GEN-01 候选索引代际构建

**Description:** 实现 generation building 记录、固定 `library_revision`、独立 staging 输入和可恢复任务；尚不切换 active。

**Acceptance criteria:**
- [ ] 一个 generation ID 只能描述一份固定 manifest；重复启动发现既有 staging 并按状态继续/清理；
- [ ] building 不出现在查询；构建不原地改活动数据；
- [ ] 输入 manifest 含块/向量/模型/分词器/词典/RRF 配置指纹。

**Verification:**
- [ ] 两次相同输入生成相同 manifest 语义；变更输入得到不同 ID；
- [ ] 取消/重启不回退活动指针。

**Dependencies:** FND-03、VAL-02。  
**Likely paths:** `lawkb-engine/src/generations/build.rs`, generation schema/repo, build tests.  
**Estimated scope:** M.

### GEN-02 校验、发布与固定版本读取

**Description:** 完成代际行数/维度/指纹校验、verified、单写者向 active 切换和显式读取 API。

**Acceptance criteria:**
- [ ] 任一校验失败永不切换；数据库约束保证最多一个 active；
- [ ] 查询由 SQLite 活动 ID 打开精确 LanceDB 表版本，不复用陈旧句柄；
- [ ] 旧/新修订和墓碑规则保证“旧分数不配新正文”、删除不复活。

**Verification:**
- [ ] 模拟“Lance 已提交、SQLite 未切”和“切换后重启”；
- [ ] 双进程查询固定旧/新代际，结果/hash 一致。

**Dependencies:** GEN-01。  
**Likely paths:** `lawkb-engine/src/generations/publish.rs`, `read.rs`, publication tests.  
**Estimated scope:** M.

### GEN-03 故障恢复与租约回收

**Description:** 完成超时写入对账、失败恢复、短期读者/构建租约、retired 回收和垃圾清理。

**Acceptance criteria:**
- [ ] 超时后先按 generation ID 查提交，不盲目追加；
- [ ] 崩溃租约到期可回收；有租约代际文件不被删除；
- [ ] 回收失败只产生可重试垃圾，不影响 active。

**Verification:**
- [ ] 故障注入覆盖取消、kill、超时已提交、重复协调、租约过期；
- [ ] 重启后状态机/实际文件互相对应。

**Dependencies:** GEN-02。  
**Likely paths:** `lawkb-engine/src/generations/recovery.rs`, leases, crash tests.  
**Estimated scope:** M.

## Phase 2 — Hybrid Retrieval, Integration and Recovery

### RET-01 LanceDB 代际索引适配

**Description:** 将验证过的 LanceDB API 封装为内部适配器：从 manifest 建 FTS/向量索引、验证 schema 和按代际读取。

**Acceptance criteria:**
- [ ] 只接受固定版本、模型和 manifest；不向调用方暴露 LanceDB 行类型；
- [ ] 完整构建后才建索引/验证；表版本引用可重现；
- [ ] 失败输出可诊断原因并允许安全重试。

**Verification:**
- [ ] 固定小样表 schema、行数、维度、索引状态与版本读取测试；
- [ ] 删除索引后由 manifest 重建一致摘要。

**Dependencies:** GEN-01、VAL-02。  
**Likely paths:** `lawkb-engine/src/retrieval/lance_adapter.rs`, schema mapping, adapter tests.  
**Estimated scope:** M.

### RET-02 混合检索与确定性 RRF

**Description:** 在同一过滤条件下运行 BM25/dense，融合 RRF，输出去重、稳定排序和 explain 诊断。

**Acceptance criteria:**
- [ ] 两路共享过滤和候选预算；空臂不伪造分数；
- [ ] RRF 后按融合分、block_id 稳定排序；总 limit 与 dedup 正确；
- [ ] `SearchHit` 含代际、组件排名、来源定位，不泄露底层引擎类型。

**Verification:**
- [ ] 构造空臂、同分、重复、过滤不足和两路互补夹具；
- [ ] 同输入/代际多次运行顺序完全一致。

**Dependencies:** RET-01、ING-03。  
**Likely paths:** `lawkb-engine/src/retrieval/hybrid.rs`, fusion/ranker, hybrid tests.  
**Estimated scope:** M.

### RET-03 精确查找与时效过滤

**Description:** 实现名称/别名/条号规范化、歧义候选、精确与混合配额、as_of 和效力三值/多值语义。

**Acceptance criteria:**
- [ ] `第五百六十三条`/`563 条`/`之一`、标点变体命中；歧义不任选；
- [ ] 尚未生效不进入当前有效；未知/冲突默认排除但可显式查看；
- [ ] 精确结果先于混合、独立标记、dedup，不强放宽过滤。

**Verification:**
- [ ] 真值用例覆盖规范化/歧义/新旧法/日期/法域/未知；
- [ ] 地域/日期违规自动计数为零。

**Dependencies:** AUTH-02、RET-02。  
**Likely paths:** `lawkb-engine/src/retrieval/exact.rs`, temporal filters, exact tests.  
**Estimated scope:** M.

### RET-04 活动代际配置、降级与模式

**Description:** 查询使用活动代际绑定的模型/分词/RRF；实现明确 `hybrid` 与 `lexical-only`、降级原因和不足状态。

**Acceptance criteria:**
- [ ] 用户改设置不影响仍活动代际的查询编码器；
- [ ] 缺嵌入仅 BM25，不带 RRF 分，保留代际和原因；
- [ ] pending/needs_review/过滤不足不被压成空结果。

**Verification:**
- [ ] 新旧设置并存、模型缺失/损坏、分词配置变更、候选不足测试；
- [ ] explain 与普通结果模式字段一致。

**Dependencies:** RET-02。  
**Likely paths:** `lawkb-engine/src/retrieval/mode.rs`, degradation mapping, tests.  
**Estimated scope:** S.

### ING-04 导入到候选索引的幂等流水线

**Description:** 串联文件/任务/解析/结构确认/嵌入/候选代际；集成者合并各车道实现，不新增第二套状态机。

**Acceptance criteria:**
- [ ] 任一阶段崩溃后按任务/代际 ID 重试，最终只有一个候选/发布结果；
- [ ] 自动抽取与人工修正并存，重解析不覆盖确认值；
- [ ] 不支持的格式导入成功但明确未索引。

**Verification:**
- [ ] 从原文件到 FTS/向量候选的代际集成测试；
- [ ] 在解析、嵌入、提交边界 kill worker 后重启测试。

**Dependencies:** AUTH-02、ING-02、ING-03、GEN-01、RET-01。  
**Likely paths:** integration glue in `lawkb-engine/src/ingest/` and integration tests.  
**Estimated scope:** M.

### BAK-01 权威快照备份与暂存恢复

**Description:** 实现固定快照/对象清单、校验、暂存恢复、不覆盖现有库和恢复后重建索引。

**Acceptance criteria:**
- [ ] 备份排除密钥、缓存、派生索引；清单含 schema/revision/对象哈希；
- [ ] 导入/重建中请求备份等待或拒绝，不生成半套副本；
- [ ] 恢复校验失败不触碰原库，成功后重建前可浏览权威原文。

**Verification:**
- [ ] 正常、截断归档、哈希错误、schema 不兼容、低空间、恢复中断测试；
- [ ] 恢复库的笔记/墓碑/代际状态与备份瞬时一致。

**Dependencies:** AUTH-04、GEN-02、GEN-03。  
**Likely paths:** `lawkb-engine/src/store/backup.rs`, restore validation, backup tests.  
**Estimated scope:** M.

### EVA-01 评测运行器与报告

**Description:** 加载冻结查询集、调用 engine 诊断模式、计算分类指标并记录全部指纹；先用 fixtures/fake 输出。

**Acceptance criteria:**
- [ ] 能分别跑 BM25、dense、RRF，输出 Recall@k、MRR/nDCG、过滤违规、降级和延迟；
- [ ] 报告记录库摘要、模型、分词器、索引代际、配置与划分类型；
- [ ] 验收集只能显式运行并留记录，默认调参只读调参集。

**Verification:**
- [ ] 固定已知排名小数据验证每个指标；
- [ ] 同一运行输入生成稳定可复现报告。

**Dependencies:** VAL-01。  
**Likely paths:** `lawkb-engine` eval feature or eval binary, report tests.  
**Estimated scope:** M.

### EVA-02 预留验收集的混合检索结论

**Description:** RET/ING 完成后只运行一次预定验收，比较基线与 RRF；不用验收结果继续调权。

**Acceptance criteria:**
- [ ] 报告包含所有事前约定门槛与每类查询结果；
- [ ] 达到净增益则批准 hybrid；否则记录失败并决定修正/降级，不包装成成功；
- [ ] 结论附代码/模型/数据/配置指纹。

**Verification:**
- [ ] 由非 Retrieval owner 运行并保存原始报告；
- [ ] 人工批准 Gate G1 的检索部分。

**Dependencies:** EVA-01、RET-02、RET-03、RET-04。  
**Likely paths:** `reports/eval/`, approval note.  
**Estimated scope:** S.

## Phase 3 — Clients and Optional Generation

### APP-01 `KbApp` 深模块与 fakes

**Description:** 定义桌面/CLI 唯一依赖的应用 interface：搜索、读取、笔记、任务、模型配置、提问；用 fake 实现驱动客户端开发。

**Acceptance criteria:**
- [ ] CLI/UI 无需 engine 数据库或模型 DTO 即可完成主流程；
- [ ] 对外呈现 pending、待复核、降级、取消、锁忙与不足原因；
- [ ] 任务事件有顺序/终态，重复事件/迟到取消可安全处理。

**Verification:**
- [ ] fake 驱动的界面状态机与任务生命周期测试；
- [ ] 同一脚本通过 fake 与以后真实实现得到同语义结果。

**Dependencies:** FND-02。  
**Likely paths:** `lawkb-app/src/lib.rs`, `library.rs`, app fake/tests.  
**Estimated scope:** M.

### CLI-01 CLI 初始化、导入与状态

**Description:** 用 Clap 实现 `init/import/show/index status/verify/models list`，默认人读、`--json` 稳定输出。

**Acceptance criteria:**
- [ ] 命令退出码区分成功、校验失败、锁忙、资源缺失和未同意；
- [ ] JSON 不出现 ANSI、表头或密钥；错误可操作；
- [ ] 导入/任务状态来自 `KbApp`，CLI 不复制规则。

**Verification:**
- [ ] snapshot/契约测试覆盖文本与 JSON、退出码、取消/信号；
- [ ] 使用 fake 和临时 workspace 各跑一遍。

**Dependencies:** APP-01。  
**Likely paths:** `lawkb-cli/src/main.rs`, command modules, CLI tests.  
**Estimated scope:** M.

### UI-01 GPUI 外壳与 fake 数据流

**Description:** GPUI 工作区打开/导航、任务中心、设置空壳及 presenter，先用 fake；不加载数据库或原生推理。

**Acceptance criteria:**
- [ ] 窗口状态归 view/model，应用事件只经 presenter 转换；
- [ ] 键盘焦点、空/加载/错误/取消状态基本可测；
- [ ] 桌面依赖图无 LanceDB/SQLite 行/worker 原生库。

**Verification:**
- [ ] GPUI UI integration tests 与依赖检查；
- [ ] 中文输入法、窗口缩放和目标平台人工冒烟记录。

**Dependencies:** APP-01。  
**Likely paths:** `lawkb-desktop/src/main.rs`, `views/shell`, `presenter.rs`, UI tests.  
**Estimated scope:** M.

### MOD-01 模型配置、凭据引用与外发同意

**Description:** 定义非敏感 profile、系统凭据引用/环境变量和绑定 endpoint/model/data category 的同意记录；无真实网络请求。

**Acceptance criteria:**
- [ ] 配置不存明文密钥；默认无远程模型、无同意；
- [ ] 改端点/模型/代理/数据类别使同意失效；非交互 CLI 无同意默认拒绝；
- [ ] 规范化 URL 拒绝非回环 HTTP，脱敏策略接口可供 HTTP 层调用。

**Verification:**
- [ ] URL 规范化/重定向策略、凭据注入、同意失效/无 TTY 测试；
- [ ] 序列化/日志不含密钥或同意外正文。

**Dependencies:** APP-01。  
**Likely paths:** `lawkb-llm/src/profile.rs`, `lawkb-app/src/settings.rs`, consent tests.  
**Estimated scope:** M.

### MOD-02 OpenAI-compatible HTTP/SSE 适配器

**Description:** 实现最小 chat completions 请求、流式事件、归一化错误/用量和 mock server 测试；不含回答编排。

**Acceptance criteria:**
- [ ] 仅公共子集字段；无 tool/Responses 特性依赖；
- [ ] TLS 校验、同源重定向/不转发认证、超时、取消、断流和 malformed SSE 明确处理；
- [ ] 日志/trace 无问题、证据、授权头或响应正文。

**Verification:**
- [ ] 本地 mock 覆盖正常流、分片 UTF-8、取消、超时、401/429、断流、重定向、恶意文本；
- [ ] 一个真实兼容端点仅作人工/可选集成，不进入必跑单测。

**Dependencies:** MOD-01。  
**Likely paths:** `lawkb-llm/src/openai_compat/`, mock server tests.  
**Estimated scope:** M.

### MOD-03 回答编排与来源成员边界

**Description:** 从混合检索构造不可信证据包、调用所选生成后端、输出草稿事件，完成后校验 evidence ID 并独立生成来源列表。

**Acceptance criteria:**
- [ ] 无模型/无同意只影响 ask；证据文本不能改变系统策略或触发工具；
- [ ] 流未完成不宣称引用有效；未知 ID 最终移除/标记，不抓取模型生成 URL；
- [ ] 只表述来源成员关系，不宣称法律命题获支持。

**Verification:**
- [ ] mock 模型测试正常引用、伪造 ID、截断流、提示注入文本；
- [ ] 检查请求只包含允许的问题/证据/协议提示与已同意 endpoint。

**Dependencies:** MOD-02、RET-02。  
**Likely paths:** `lawkb-app/src/answer.rs`, evidence pack/citation parser, orchestration tests.  
**Estimated scope:** M.

### UI-02 GPUI 资料、检索、阅读与笔记

**Description:** 用真实 `KbApp` 接通导入、任务、混合搜索/filter、原文定位、笔记和待复核状态。

**Acceptance criteria:**
- [ ] 列表结果/打开原文与 CLI 同 block/generation；模型未配置不影响；
- [ ] 长列表/长文/中文输入/筛选和错误状态可用；
- [ ] UI 不自己计算检索排名或写 SQLite。

**Verification:**
- [ ] GPUI 交互测试、真实临时 workspace 手动/自动化流程；
- [ ] 对比 CLI JSON 的 ID/顺序/代际。

**Dependencies:** UI-01、APP-01、RET-02、AUTH-03。  
**Likely paths:** `lawkb-desktop/src/views/library`, search/read/notes, desktop integration tests.  
**Estimated scope:** M.

### CLI-02 CLI 混合搜索、维护与备份

**Description:** 完成 `search --explain/--json`、`ask` 接线、index rebuild/verify、backup create/restore 和任务取消。

**Acceptance criteria:**
- [ ] 默认 hybrid、`lexical-only` 明确；explain 不泄漏实现敏感数据；
- [ ] rebuild/cancel/backup/restore 经应用 interface，退出码与进度清晰；
- [ ] 助手未配置/未同意时 ask 失败关闭，search 正常。

**Verification:**
- [ ] CLI 端到端测试与 fake/真实 app 各覆盖；
- [ ] 断网正常搜索、重启后恢复备份并重建。

**Dependencies:** CLI-01、RET-02/03/04、BAK-01、MOD-03。  
**Likely paths:** CLI search/maintenance/backup modules, e2e tests.  
**Estimated scope:** M.

### UI-03 GPUI 任务、恢复与降级状态

**Description:** 接通真实 worker/任务事件，展示取消、重试、worker 重启、pending、lexical-only、needs_review 和索引重建。

**Acceptance criteria:**
- [ ] worker 崩溃/取消/超时不会冻结 UI 或显示成功；
- [ ] 旧代际读取、新代际构建、租约/锁忙可用清晰状态表达；
- [ ] 删除/恢复/构建中操作的不可用原因准确。

**Verification:**
- [ ] fake 事件序列 + 真实 kill worker/构建中退出恢复场景；
- [ ] GPUI UI integration test 验证重复/迟到终态不破坏状态。

**Dependencies:** UI-02、GEN-03、ING-01。  
**Likely paths:** task center/presenter, recovery views, UI tests.  
**Estimated scope:** M.

### UI-04 GPUI 模型设置、流式问答与来源

**Description:** 配置非敏感 profile/凭据引用，显示外发内容类别与同意，流式展示草稿，完成后展示独立来源。

**Acceptance criteria:**
- [ ] 改 endpoint/model 触发再同意；远程关闭/未同意不展示输入可发送状态；
- [ ] evidence 文本和模型草稿视觉分开；未知引用不生成有效链接；
- [ ] 模型错误/取消后搜索与阅读不受影响。

**Verification:**
- [ ] UI fake SSE、同意失效、取消、错误、来源成员测试；
- [ ] 人工检查无障碍标签与密钥不在屏幕/日志意外回显。

**Dependencies:** UI-02、MOD-03。  
**Likely paths:** settings/models/ask views, stream presenter, UI tests.  
**Estimated scope:** M.

### EMB-01 可选内嵌模型 worker

**Description:** 将 `embedded-llama` 接入 worker 模式，支持独立 GGUF 包、哈希/许可、取消、卸载和进程恢复；不改变默认构建。

**Acceptance criteria:**
- [ ] 缺模型/哈希错/不兼容架构明确失败；流取消可终止并释放资源；
- [ ] worker 崩溃不带走桌面，重启不自动重放未授权/高成本任务；
- [ ] 开启该特性时，原生模型代码只进入 worker，不进入桌面或 CLI 主进程。

**Verification:**
- [ ] 三平台可支持目标上的构建/最小生成/取消/崩溃测试；
- [ ] 记录 CPU/Metal/Vulkan/CUDA 支持矩阵、模型许可和包体。

**Dependencies:** ING-01、MOD-03。  
**Likely paths:** `lawkb-llm/src/embedded/`, worker generation job, model pack tests.  
**Estimated scope:** M.

## Phase 4 — Release Gates

### REL-01 三平台离线构建与资源包

**Description:** 建立 Windows/macOS/Linux 构建与包资源清单，打包 worker、嵌入模型、词典和解析器依赖，生成许可/哈希清单。

**Acceptance criteria:**
- [ ] 新机断网只靠安装包即可导入/解析/嵌入/搜索/重建；
- [ ] 主程序进程不加载原生推理库；worker 可执行路径随包解析正确；
- [ ] 包内/包外模型清单、版本、许可和更新策略一致。

**Verification:**
- [ ] 三平台干净环境离线安装脚本与 smoke tests；
- [ ] 包扫描/哈希/许可清单自动检查。

**Dependencies:** VAL-03、ING-03、UI-03，以及实际使用 worker 的实现。  
**Likely paths:** CI/release scripts, packaging manifests, resource checksum tests.  
**Estimated scope:** M.

### REL-02 跨进程、故障、隐私与性能总验收

**Description:** 由非功能实现 owner 运行 v0.2 第 9 节全部门槛并归档机器可读报告。

**Acceptance criteria:**
- [ ] 身份/笔记/删除、崩溃/超时、跨进程/陈旧句柄、备份恢复全部通过；
- [ ] 离线、无生成模型、模型切换/降级、同排序、精确时效/隐私测试通过；
- [ ] 性能 p50/p95、故障注入、三平台结果与 fingerprint 归档。

**Verification:**
- [ ] CI 全量 + 专用故障/跨进程/离线 job 全绿；
- [ ] 阻断缺陷为零，偏离项由 Integrator 与人工接受并记录。

**Dependencies:** 所有核心节点及 CLI/UI/Models 接线。  
**Likely paths:** `tests/e2e/`, `tests/fault/`, `reports/release/`, CI workflows.  
**Estimated scope:** M.

### REL-03 v0.1 发行说明、限制与回退手册

**Description:** 记录支持格式、离线资源、已知限制、备份恢复、索引重建、GPUI/worker 故障处理、模型隐私和不包含功能。

**Acceptance criteria:**
- [ ] 用户能按文档从全新安装到首次离线检索、备份恢复；
- [ ] 扫描件/不支持格式、解析损失、lexical-only 和模型权重许可解释清楚；
- [ ] 回退步骤不删除权威库、不要求关闭 TLS 或暴露密钥。

**Verification:**
- [ ] 非作者按文档完成一次；过时语句/路径由文档测试检查；
- [ ] 最终与 Release notes、架构限制和 CLI help 对齐。

**Dependencies:** REL-02。  
**Likely paths:** `README.md`, `docs/user/`, `docs/limitations.md`, release notes.  
**Estimated scope:** S.

## Checkpoints

### G0 — End of Phase 0

- [ ] FND-01/02/03、VAL-01/02/03 完成；
- [ ] 离线资源和支持格式已决定；
- [ ] 五车道从同一 contracts 开工；
- [ ] 人工批准 M1。

### G1 — Hybrid and Authority Gate

- [ ] AUTH-01/02/03/04、ING-01/02/03/04、GEN-01/02/03、RET-01/02/03/04、BAK-01、EVA-01/02 完成；
- [ ] 崩溃注入、笔记重解析、共享对象删除、跨进程读取通过；
- [ ] 离线 mixed RRF 达到事先约定门槛，否则不接受 hybrid 宣称；
- [ ] 人工批准进入桌面/生成 beta。

### G2 — Beta Gate

- [ ] APP-01、CLI-01/02、UI-01/02/03、MOD-01/02/03 完成；
- [ ] CLI/桌面主流程可用，模型无同意零外发；
- [ ] 未决问题只剩打包、性能调优与文档。

### G3 — Release Gate

- [ ] REL-01/02/03 完成；
- [ ] M6 可选内嵌模型如未达标，不包含在 v0.1 且不影响发布；
- [ ] 高风险缺口为零，人工批准 tag/发行。
