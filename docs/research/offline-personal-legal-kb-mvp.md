# 个人离线法律知识库桌面端：修订版可行性调研

> **架构基线已更新。** 最新范围加入桌面 + CLI、默认混合检索与可插拔生成模型；具体选型和项目结构见[《最小个人法律知识库架构》](../architecture/minimal-hybrid-kb-design.md)。本报告继续作为数据源、许可和范围调研依据；其中早先的 FTS5/sqlite-vec 选型不再作为当前默认方案。

> 调研日期：2026-12-18  
> 本报告取代上一版报告作为当前研发范围。上一版覆盖企业知识库 Agent、服务端、Web、移动端和合规运营，范围过大；当前目标缩为一个主要供个人使用、断网可查询的本地桌面应用。

## 一、结论

**这个范围可行，而且更适合用 Rust + GPUI Kit 做。**

建议第一版做成“**资料采集与导入 → 本地解析 → 全文检索 → 原文阅读与笔记 → 备份**”的知识库，不把生成式问答作为前提。个人离线研究和检索不需要先部署大模型，也不需要服务器、账号体系、多租户或复杂 Agent。

推荐组合：

- 界面：GPUI Kit 桌面端；
- 权威数据与笔记：SQLite；
- 中文全文搜索：先用 SQLite FTS5，复杂排序需求出现后再评估 Tantivy；
- PDF、DOCX、HTML 等解析：优先验证原生 Rust 的 `docling.rs`；
- 可选语义搜索：`fastembed-rs` + `sqlite-vec` 或 LanceDB；
- 可选本地问答：接入用户自己安装的 Ollama，或单独管理 `llama.cpp` 服务；
- 开源完整应用：**Jan 和 AnythingLLM 适合做体验基线或源代码参考，不适合直接嵌入 GPUI 应用**。Cherry Studio、Khoj 和 Open WebUI 的许可证或运行架构不适合作为第一选择。

有两个事实需要修正为更准确的表述：

1. 官方名称是**国家法律法规数据库**。其网页前端确实调用 JSON 接口，但调研中未找到面向个人开发者的公开 API 文档、授权规则和 SLA；它是“可观察、可调用的站点后端接口”，不能当成有稳定契约的公共开发者 API。
2. **人民法院案例库没有发现官方开放 API**。官方用户手册明确提供逐篇“下载到本地”功能，同时网站发布版权声明。因此首版应从官方下载文件导入，不实现绕过登录、验证码或访问限制的爬虫。只有取得授权接口或其条款允许后，才增加自动同步。

## 二、数据源到底能怎么接

### 2.1 国家法律法规数据库

截至调研日，官网首页加载的 JavaScript 中可以找到 `/law-search/search/list`、`/law-search/search/flfgDetails`、`/law-search/search/enumData` 等路径；只读请求检查确认 `/law-search/search/list` 返回 `application/json`。[^flk-frontend]

这支持“技术上可以借鉴站点请求协议做实验性同步”，但还有四个限制：

- 没有查到正式发布的数据字典、版本兼容承诺、限流说明或商业使用条款；
- 响应经过 WAF，字段和路径是站点实现细节，可能无通知变化；
- 前端还包含下载、检索和验证码相关路径，不应把这些能力自动等同于开放数据许可；
- 2026 年实施的 `GB/T 47229.3—2026` 规定了法律法规电子文件交换接口，但标准面向法律法规电子文件跨系统交换，使用身份认证；它不等同于个人应用自动获得公共 API。[^gb-law-exchange]

因此，应用内部定义 `LawSourceConnector` 端口，并给出三种实现：

| 连接方式 | 用途 | 正式产品中的定位 |
|---|---|---|
| 本地文件/JSON/Markdown 导入 | 用户已有导出、测试夹具、离线补丁 | 必须支持，离线可用 |
| 法规站点公开前端接口 | 用户点击“更新法规”时增量检索和下载 | 实验性连接器；默认关闭或明确标注“非正式接口”；可随时移除 |
| 授权交换接口 | 未来取得机构访问或明确许可时接入 | 正式长期方案；不要在未取得权限前伪造其可用性 |

法规连接器只应低频访问官网、响应退避、缓存版本与来源 URL，遇验证码或访问限制立即停止并要求用户到官网手动下载。**不要实现验证码识别、代理轮换、并发抓包或绕过 WAF。**

### 2.2 人民法院案例库

法院案例库官方手册说明了按全文、标题、编号、案由等检索的方法，并在“如何查看案例”中写明：点击下载可把案例内容保存到本地，页面还提供收藏、笔记和反馈功能。[^court-helper] 这为“用户主动下载，再由桌面端导入”提供了清晰的正常使用路径。

案例库网站同时声明其著作权受法律保护，任何组织或个人不得侵犯有关权利。[^court-copyright] 因此：

- 安装包不能预装案例库全量或批量抓取的文书；
- 不应在公共代码仓库分发抓取的案例数据集；
- 个人导入、个人笔记与之后向其他用户提供同一文档库是不同行为，不能相互推导；
- 如果应用将来提供云端共享、公开检索或内置案例更新服务，应重新审查授权，而不只是检查技术可行性。

首版只需要一个可靠的“案例文件夹导入器”：识别官方下载的文件、PDF、DOCX、HTML 等，抽取文字并记录来源。下载文件的真实格式应以一组代表性样本验证，当前不假定只有一种格式。

## 三、把第一版缩到真正可完成的范围

### 3.1 第一版必须有的功能

1. **资料库**：导入法规、案例和个人资料；显示来源类型、标题、适用或效力信息、导入时间与原文入口。
2. **原文保存**：保留原始文件及其 SHA-256，抽取文本是派生数据，损坏或解析失败时可以重新生成。
3. **离线检索**：按标题、正文和结构化字段检索；命中词高亮；法规和案例使用不同筛选条件。
4. **阅读与引用**：结果直接跳到原文位置；复制引用时带法规名称/案例编号、条号或段落、来源 URL 和访问日期。
5. **个人整理**：标签、收藏和个人笔记。笔记独立于原始文档，法规更新或重新索引不能覆盖笔记。
6. **版本与更新**：同一法规的不同版本共存；更新以内容哈希去重；新版本不覆盖用户笔记。
7. **备份恢复**：可导出数据库、原文和笔记；可从备份重建全文索引。

验收时直接断网、退出账号型功能（第一版本来也没有账号）并重启应用：以上功能必须全部可用。

### 3.2 第二版再加的功能

- **语义检索**：使用本地嵌入模型，在关键词结果之外增加“意思相近”的召回，并允许用户看到它仍匹配了哪段原文。
- **本地问答**：用户自装兼容 Ollama 的本地服务后，应用把检索到的少量段落交给本机模型；答案必须带文内引用，找不到证据就不回答。
- **案例比较**：按案由、关键词、裁判日期和法院筛选；这属于检索和阅读增强，不是自动判断“本案必胜”。
- **批量更新**：仅对已确认允许访问的来源启用。

第一版不做的内容包括：账号与云同步、网页服务、手机端、多人协作、自动生成正式法律意见、代理操作、自动抓取法院材料，以及必须显卡才能启动的本地大模型。

### 3.3 为什么先不做生成式问答

“离线知识库”与“离线大模型”是两个不同目标。前者在没有模型时仍能高速查阅原文，后者会引入数 GB 模型、显卡兼容、量化效果、回答幻觉和更复杂的安装体积。如果先做本地问答，团队会把大部分时间花在模型而不是法律知识的保存、定位和检索上。

生成式问答可以成为可选附件，但不能成为打开法条、搜索和阅读原文的前置条件。

## 四、推荐架构

```mermaid
flowchart LR
    UI[GPUI Kit 桌面界面] --> APP[本地应用服务<br/>资料库、笔记、搜索、同步状态]
    APP --> DB[(SQLite<br/>元数据、版本、笔记、FTS5)]
    APP --> FILES[(原文与缓存目录)]

    LAW[法规来源连接器] --> APP
    COURT[官方案例下载文件夹] --> IMPORT[导入队列]
    PERSONAL[个人 PDF/DOCX/HTML] --> IMPORT
    IMPORT --> PARSE[docling.rs 解析]
    PARSE --> APP

    APP -. 可选 .-> EMBED[fastembed-rs / 本地嵌入服务]
    EMBED -.-> VEC[(sqlite-vec 或 LanceDB)]
    APP -. 可选 .-> LLM[Ollama / llama.cpp<br/>仅返回带来源的草稿]
```

这不是一个把远端服务搬到本机的微缩版。桌面进程可以直接完成用例，不需要 Axum、Redis、Docker、登录服务器和分布式任务队列。耗时导入、OCR 与嵌入仍应脱离 UI 线程，通过任务状态和取消机制更新界面。

建议把 Rust workspace 限制在少量 crate：

```text
crates/
  legal-core        # 文档、版本、来源、笔记、引用等纯类型
  legal-store       # SQLite、原文存储、迁移和备份
  legal-ingest      # 导入、解析器、哈希、索引任务
  legal-search      # FTS、过滤和可选向量检索
  legal-sources     # 法规连接器、文件导入与未来授权接口
  legal-desktop     # GPUI Kit views、任务状态、设置
```

核心表先保持简单：`sources`、`documents`、`document_versions`、`blocks`、`collections`、`notes`、`tags`、`sync_runs`、`index_metadata`。法条和案例共享“原文不可变 + 派生文本可重建 + 来源可追溯”的基础设施，但保留各自的元数据；不要一开始把法院案例、法律、律师文章都塞进无差别的 `chunks` 表。

中文检索先做两路：标题/精确条号的普通索引，加上 SQLite FTS5 的 `trigram` 分词。FTS5 官方说明 trigram 按连续三个字符建立索引，可支持一般子串匹配，较适合在无需额外分词器的条件下验证中文检索；[^sqlite-fts5] 对一两个字词、简称和大量同义词，再用精确索引、别名表和小词典补足。若排序质量和词频模型成为瓶颈，再切换到 Tantivy + 中文分词插件；Tantivy 官方说明其分词器可配置，并由第三方提供中文支持。[^tantivy]

## 五、开源工具怎么选

### 5.1 完整桌面应用：先判断是否值得直接改用

| 项目 | 许可证与运行形态 | 已有能力 | 与当前项目的关系 |
|---|---|---|---|
| **Jan** | 项目根许可证采用 Apache-2.0 文本，版权头请求在适当材料中署名；Rust/Tauri 桌面 | 本地模型；官方文档称项目文件会被分块、索引并在该项目会话中检索，支持 PDF、Office 等格式[^jan-files] | 最值得做功能基准和查看本地模型接入方式。若 fork，会进入 Tauri 及其前端体系，不能把其界面直接嵌入 GPUI Kit |
| **AnythingLLM Desktop** | MIT；JavaScript/Node，桌面应用 | 官方定位为 Mac/Windows/Linux 上的单用户本地 LLM、RAG 与 agent 应用，可把数据与模型留在本机[^anything-desktop] | 许可证宽松、能力全，可先拿真实法律资料试用；它是完整单体产品而非 Rust 组件库。适合作为竞品基线或接受其技术栈后 fork |
| **Cherry Studio** | AGPL-3.0；桌面客户端 | 有中文文档、知识库、资料整理和召回测试等能力[^cherry-kb] | 产品方向接近个人知识库，但 AGPL 会影响闭源分发或网络服务义务，且跨 Rust/GPUI 集成成本高；更适合研究体验，除非项目本身愿意按 AGPL 开源 |
| **Khoj** | AGPL-3.0；Python，自托管服务 + 多客户端 | 本地搜索、本地或在线模型、文件同步；开发文档使用 PostgreSQL/pgvector[^khoj-dev] | 仍是服务端架构；对单机桌面 MVP 过重，许可和运行依赖均不占优 |
| **Open WebUI** | 当前为带品牌限制的自定义 Open WebUI License；Web/Python 服务 | 成熟的本地或远端模型聊天界面与知识能力 | 不是原生离线桌面应用；许可证限制改名、去品牌等行为，不建议拿其代码作为自建客户端基础[^open-webui] |

这些项目没有解决当前最特殊的部分：两个官方数据源的可接入方式、法规版本而不是普通文档块、案例编号与法院字段、单机中文检索和用户自己的笔记。直接 fork 完整 RAG 应用仍需重写这些部分，还会继承 Electron/Node 或 Python/Postgres。

**推荐策略**：用 Jan 或 AnythingLLM 做二至三天的使用基线，记录“导入、检索、看来源、做笔记”的实际体验；自己的应用则只借用清晰的交互模式和架构思路，不复制整套平台。

### 5.2 可直接作为库或本地服务集成的组件

| 组件 | 许可证 | 当前用途 | 建议 |
|---|---|---|---|
| **GPUI Kit** | Apache-2.0 | 原生桌面 UI、树/列表、富文本、分栏、表格 | 作为壳；中文输入法、可访问性和导出仍需实机验收[^gpui] |
| **docling.rs** | 代码 MIT；随附模型另有各自许可 | Rust 原生文档转换，输出统一文档结构、Markdown/JSON；PDF、Office、HTML、扫描件等[^docling-rs] | 首选验证。它是较新的 Rust 移植项目，正式依赖前用官方样本和真实下载文件做版式、中文和失败恢复测试；模型文件须单独记录许可证和哈希 |
| **Docling Python / MinerU** | 分别是 MIT / 自定义 MinerU 许可证 | 更成熟的复杂版式、表格与 OCR 管线 | 仅当 `docling.rs` 达不到目标时作为可选外置转换器或训练阶段的对照，不把 Python 运行时默认塞进桌面安装包[^mineru] |
| **SQLite + FTS5** | SQLite 为公共领域，FTS5 是 SQLite 一部分 | 本地元数据、事务、笔记、全文检索 | 首选基础，不增加常驻服务[^sqlite] |
| **Tantivy** | MIT | 可嵌入的 Rust 全文索引，支持自定义与第三方中文分词 | 保留为规模化排序升级选项，不在 MVP 同时维护两套搜索后端 |
| **fastembed-rs** | Apache-2.0 | Rust 本地向量与重排 | 第二阶段使用；嵌入模型自身的许可与体积单独处理[^fastembed] |
| **sqlite-vec** | Apache-2.0 | SQLite 向量扩展 | 适合先做小规模语义召回，继续沿用 SQLite；要实测自己的数据量、过滤和恢复行为[^sqlite-vec] |
| **LanceDB** | Apache-2.0 | 可嵌入的 Rust/Lance 向量检索库 | 当数据分块和向量规模明显超出 SQLite 便利范围时再选，不必首发同时引入两套库[^lancedb] |
| **Ollama / llama.cpp** | MIT；模型权重另行许可 | 用户本机的生成模型与嵌入服务 | 第一阶段只做可选适配器。优先兼容用户已安装的 Ollama；若自己捆绑 `llama.cpp`，须承担跨平台二进制、显卡库、更新和进程管理[^local-llm] |

许可证核对只能决定代码能否复用，不能覆盖模型权重、字体、OCR 模型、词典和案例内容。应用内应维护第三方声明，安装可选模型时显示来源、大小、许可证、哈希和磁盘位置。

## 六、实施顺序与验证门槛

### 步骤 0：先取样本，不再先设计大而全架构

选择一个实际使用场景，例如个人研究劳动合同解除问题。收集一小批手动从官网下载的法规和案例文件，连同个人 PDF 一起作为固定测试集。记录每份文件的真实格式、大小、是否扫描、是否加密、表格/脚注是否能保真，以及官网下载文件名是否足以提供编号和元数据。

同时用三个问题作为接口调查的终止点：

- 法规页面接口是否需要用户同意或正式条款？
- 能否稳定识别旧版本及其效力信息，而不只取得“当前版”？
- 法院下载文件能否按官方路径正常取得，并保留编号、案由、日期与 URL？

如果数据源条款不清，先发布纯文件导入版，不为自动同步阻塞核心产品。

### 步骤 1：三至五周的纯离线 MVP

以一名 Rust 开发者和持续的真实使用反馈估算：

- GPUI 三栏界面：资料库/筛选、结果列表、原文阅读与笔记；
- SQLite 迁移、原文哈希、导入队列、失败原因和重试；
- 先用 `docling.rs` 处理 PDF、DOCX、HTML，文本型 PDF 优先；
- 中文全文检索、高亮、筛选和跳到原文；
- 备份、恢复、索引重建与离线验收。

退出条件：断网重启后，全部样本可查可读；关闭网络不会出现弹窗或阻塞；删除派生索引可由原文件重建；用户笔记在重新导入前后不变。

### 步骤 2：一至两周接入法规更新

先实现用户提供导出文件的标准导入格式，再加上可选站点连接器。连接器必须独立于领域模型：字段变化时只修适配器；接口不可用时用户可以继续使用已保存版本并看到“本次未更新”，不能损坏已有知识库。

### 步骤 3：案例与个人资料导入

把官方下载目录作为普通本地来源。原文只读存放，文本解析失败时仍能打开原文件并记录原因。不得把案例库登录态、Cookie 或验证码令牌交给桌面应用长期保存。

### 步骤 4：最后增加本地问答

语义搜索先上线，再考虑生成。先验证嵌入模型在真实法律查询上的召回，不先比模型参数量。问答阶段传给模型的每一段都保留文档版本和块 ID；回答生成后再检查引用是否真的来自本次检索，无法核验就展示为“未验证草稿”。模型完全不可用时，搜索与阅读继续工作。

## 七、产品与数据规则

- **显眼区分来源层级**：国家法律、行政法规、地方性法规、司法解释、指导性案例、入库参考案例及个人资料不能只靠颜色混合显示一个“相似度”。
- **更新是新增版本**：旧法文本和用户笔记保留，当前版与历史版可以比较。只删索引、不删原始版本。
- **本地优先不是绝对隐私**：只要使用连接器访问官网，站点仍会看到网络请求；只在用户点击更新时联网并展示访问域名。遥测默认关闭，不默认上传查询、笔记或错误堆栈。
- **法院内容不做预置共享包**：由用户通过官方下载取得并导入自己的设备。
- **回答权责清楚**：检索排序和本地模型摘要都不是法律意见；界面应把模型文本与权威原文视觉上分开，复制引用时优先复制原文而非生成内容。

## 八、最终建议

不需要先做一个跨端法律咨询平台。建议把产品一句话限定为：

> **一款个人使用的离线法律资料库：把自己有权取得的法规和案例保存在本机，能搜、能读、能定位、能做笔记，联网只用于用户发起的资料更新。**

技术上是“**GPUI Kit 外壳 + Rust 本地核心 + SQLite/FTS5 + docling.rs**”；开源完整应用主要用来做基线。首个版本不接 LLM，法规同步做成可替换的实验性连接器，法院数据走官方下载后的本地导入。这样最能在较小范围内交付一个真正离线、可恢复、可核验的知识库。

---

## 参考资料

[^flk-frontend]: [国家法律法规数据库](https://flk.npc.gov.cn/)及其调研日加载的前端脚本。本次在脚本中找到 `/law-search/search/list`、`/law-search/search/flfgDetails` 等站点调用路径，并对列表路径做了只读响应检查；未找到独立发布的开发者 API 文档或 SLA。
[^gb-law-exchange]: [GB/T 47229.3—2026《法律法规电子文件 第3部分：交换接口》](https://openstd.samr.gov.cn/bzgk/std/newGbInfo?hcno=B4AB2A39F71E33D5E156C6B981B5F3D3)，官方公开标准信息。该标准不等同于向个人开放无认证公共 API。
[^court-helper]: [人民法院案例库用户手册](https://rmfyalk.court.gov.cn/dist/helper.html)：“如何查看案例”中关于检索、段落定位、下载到本地、收藏和笔记的说明。
[^court-copyright]: [人民法院案例库版权声明](https://rmfyalk.court.gov.cn/banquan.html)。
[^sqlite-fts5]: [SQLite FTS5 Extension](https://www.sqlite.org/fts5.html)：Tokenizer 与 Trigram Tokenizer 章节。
[^sqlite]: [SQLite Copyright](https://www.sqlite.org/copyright.html)：SQLite 源码的公共领域说明。
[^tantivy]: [Tantivy repository](https://github.com/quickwit-oss/tantivy)：Rust 全文搜索引擎、可配置分词器及第三方中文分词实现说明。
[^jan-files]: [Jan — File Upload](https://www.jan.ai/docs/desktop/file-upload)与 [Projects](https://www.jan.ai/docs/desktop/projects)；[Jan repository](https://github.com/janhq/jan) 及根目录 LICENSE。
[^anything-desktop]: [AnythingLLM Desktop Installation Overview](https://docs.anythingllm.com/installation-desktop/overview)与 [Desktop storage](https://docs.anythingllm.com/installation-desktop/storage)；[Mintplex-Labs/anything-llm](https://github.com/Mintplex-Labs/anything-llm)。
[^cherry-kb]: [Cherry Studio 知识库文档](https://docs.cherry-ai.com/cherry-studio/preview/knowledge-base)；[CherryHQ/cherry-studio](https://github.com/CherryHQ/cherry-studio) 当前仓库元数据为 AGPL-3.0。
[^khoj-dev]: [Khoj Development](https://docs.khoj.dev/contributing/development/)；[khoj-ai/khoj](https://github.com/khoj-ai/khoj) 当前仓库元数据为 AGPL-3.0。
[^open-webui]: [Open WebUI LICENSE](https://github.com/open-webui/open-webui/blob/main/LICENSE)及仓库文件；该自定义许可证对去除或改动品牌名称、标识有限制，不能按普通 BSD 许可证处理。
[^gpui]: [GPUI Kit 文档](https://gpui-kit.com/docs/)与 [Installation](https://gpui-kit.com/docs/installation/)。
[^docling-rs]: [docling-project/docling.rs](https://github.com/docling-project/docling.rs)及其 `docs/MODELS_NOTICE.md`；代码 MIT，随附模型按上游各自许可证处理。
[^mineru]: [MinerU repository](https://github.com/opendatalab/MinerU) 与项目许可证/更新记录；其当前许可为基于 Apache 2.0 的自定义 MinerU 许可证，不应直接称为标准 Apache-2.0。
[^fastembed]: [fastembed-rs](https://github.com/Anush008/fastembed-rs)：Rust 本地向量与重排库，仓库许可证 Apache-2.0。
[^sqlite-vec]: [asg017/sqlite-vec](https://github.com/asg017/sqlite-vec)：可在本地 SQLite 中使用的向量搜索扩展，仓库许可证 Apache-2.0。
[^lancedb]: [lancedb/lancedb](https://github.com/lancedb/lancedb)：Rust 为核心的嵌入式向量检索库，仓库许可证 Apache-2.0。
[^local-llm]: [Ollama repository](https://github.com/ollama/ollama)、[Ollama 本地 API 文档](https://github.com/ollama/ollama/blob/main/docs/api.md)、[llama.cpp repository](https://github.com/ggml-org/llama.cpp)及其 server 文档；软件仓库许可证与所下载模型权重许可分别检查。
