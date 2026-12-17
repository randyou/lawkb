# `moyupeng0422/legal-tools` 接口使用情况核查

> 核查日期：2026-12-18  
> 仓库：<https://github.com/moyupeng0422/legal-tools>  
> 检查提交：`ffdbd08253a6c910fc98fed0ec2f06718e442eaa`（2026-11-26）  
> 范围：仓库中的“国家法律法规数据库 MCP”和“人民法院案例库 MCP”实际可执行 Python 源码。`references/` 中列出但源码没有调用的接口单独区分。本文只做源码核查，没有使用登录账号或请求受保护的法院数据。

## 一、结论

该项目实际上把两个站点当作两套独立数据源：

- **法规端**：无登录 Token；调用 `https://flk.npc.gov.cn/law-search/` 下的普通检索、详情、命中片段、分类枚举、联想、推荐、下载和高级检索接口。详情只有目录/元数据，完整正文要再请求下载接口，拿到对象存储签名 URL 后下载 DOCX，再用 Pandoc 转成 Markdown。
- **案例端**：不是公开无认证 API。基础路径为 `https://rmfyalk.court.gov.cn/cpws_al_api/api/`，需要浏览器登录后获得的 `faxin-cpws-al-token`，部分流程还携带 `faxin-cpws004-token` Cookie。实际使用搜索、详情、用户信息、XML 枚举和七类左侧聚类接口。
- **案例导出没有调用下载接口**：项目通过 `cpwsAl/content` 获取包含 HTML 片段的 JSON，再自行拼装 Markdown。参考文档列出的 `contentDownload` 等接口没有被当前 MCP 服务代码使用。
- 两个采集器都是站点实现细节的逆向适配，没有在这两个目录内看到官方开发者 API 文档或许可依据。法规端较适合做小型实验性连接器；案例端的认证方式不宜照搬到个人桌面应用。

## 二、国家法律法规数据库

基础地址和通用请求头定义在 [`client.py` 第 10–19 行](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/client.py#L10-L19)：

```text
Base URL: https://flk.npc.gov.cn/law-search/
Content-Type: application/json
Referer: https://flk.npc.gov.cn/
Origin: https://flk.npc.gov.cn
```

客户端对同一进程的请求做 0.5 秒间隔控制；POST/GET 都检查 JSON 的 `code == 200`。下载签名文件时另建 HTTP 客户端直接 GET 返回的 URL。[客户端实现](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/client.py#L40-L77)

### 2.1 普通 MCP 工具实际调用的接口

| 接口 | 方法与关键参数 | 用途及解析 |
|---|---|---|
| `/search/list` | `POST`；`searchContent`、`searchType`、`searchRange`、`flfgCodeId[]`、`zdjgCodeId[]`、`gbrqYear[]`、`sxx[]`、分页、排序 | 返回 `rows`，核心字段为 `bbbs`（版本 ID）、`title`、公布/施行日期、`sxx`、分类、制定机关；标题可能含高亮 HTML。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L62-L75) |
| `/search/flfgDetails?bbbs={bbbs}` | `GET` | 返回 `data`：元数据、`content` 结构树、`lsyg` 历史版本、`xgwj`、`xgzl`、`ossFile` 等。`content` 是目录/章节/条标题树，**不带完整条文正文**。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L102) |
| `/search/hitDisplay` | `POST`；`bbbs`、`searchContent`、`searchType`、`searchRange` | 在指定法规中返回命中片段，格式化器读取 `contentHitDisplay`。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L132-L140) |
| `/search/enumData` | `GET` | 一次返回 `flfgfl` 法律分类树和 `zdjgfl` 制定机关树，供搜索过滤。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L167-L170) |
| `/prompts/search?title={title}` | `GET` | 搜索关键词自动补全。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L195) |
| `/search/recommend?bbbs={bbbs}` | `GET` | 某部法规的相关推荐。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L221) |
| `/download/pc?bbbs={bbbs}&fileType={docx\|word}` | `GET` | 返回 `data.url` 等下载信息。源码实际参数名是 `fileType`；其 Markdown 参考文档另一处写成 `format`，说明文档与实现并不完全一致。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L247-L250) |

法规完整导出实际按以下顺序执行：

1. 调详情接口取得元数据与结构树；
2. 调 `/download/pc?bbbs={bbbs}&fileType=docx` 取得签名 URL；
3. 直接 GET 该 URL 下载 `.docx`。源码注释说明这是 `flkoss.obs-bj2.cucloud.cn` 签名链接，不是 `/law-search/` 下的相对路径；
4. 调用本机 Pandoc 转 Markdown，再根据详情结构清理并写入 Obsidian 文件。没有 Pandoc 或下载失败时降级为只含目录标题的“骨架”文件。[完整导出实现](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L390-L485)

### 2.2 高级检索接口

| 接口 | 请求体要点 | 用途 |
|---|---|---|
| `/highSearch/highSearch` | `dataList[]` + `orderByParam` + 分页。每项含 `fieldName`、`values[]`、`searchType`、`link`、`index` | 多字段组合检索。字段包括标题、正文、相关资料、公布/施行日期、法律分类、制定机关和时效性；`link`：0=AND、1=OR、2=NOT。[模型转换](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/models.py#L178-L239) |
| `/highSearch/hitDisplay` | `{ "bbbs": "...", "dataList": [...] }` | 使用同一组高级条件和指定法规取得命中片段。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L301-L319) |
| `/highSearch/xgzl` | `{ "bbbs": "...", "dataList": [...] }` | 取得指定法规的相关资料，例如修改决定、实施细则。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/scripts/server.py#L334-L347) |

### 2.3 参考文档提到、但两个 MCP 的可执行文件没有调用

仓库的 [`05-flk-api-reference.md`](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/国家法律法规数据库MCP/references/05-flk-api-reference.md) 还记录首页聚合、批量下载、移动端下载、OFD 预览等接口。它们不是当前 `server.py`、`client.py` 或导出脚本实际请求的接口，不应看作已经实现或验证过的能力。

## 三、人民法院案例库

基础地址定义在 [`client.py` 第 15 行](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/client.py#L15)：

```text
https://rmfyalk.court.gov.cn/cpws_al_api/api/
```

### 3.1 认证方式

客户端发送：

```text
faxin-cpws-al-token: <token>
```

当存在第二个令牌时，还把 `faxin-cpws004-token=<值>` 放进 `Cookie`。源码从响应 `Set-Cookie` 提取刷新后的短令牌，并在收到业务码 `401` 时从本地文件重新同步令牌后重试一次。[会话与鉴权代码](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/client.py#L39-L109)

自动登录路径使用 Playwright 启动有界面的 Edge，访问受保护列表页，跳转至 `account.court.gov.cn` 登录页，填入环境变量中的账号和密码，再从浏览器 Cookie 提取 `faxin-cpws-al-token` 和 `faxin-cpws004-token`。[登录实现](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/login_rmfyalk.py#L285-L434) 仓库参考文档将短令牌有效期写为约 4 小时，并说明没有 API Key 或官方刷新机制。[项目参考文档](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/references/api-reference.md#L8-L40)

### 3.2 实际接口

| 接口 | 方法与关键参数 | 用途及解析 |
|---|---|---|
| `/cpwsAl/search` | `POST`；顶层 `page`、`size`、`lib:"qb"`、`searchParams` | 普通和高级检索共用。`searchParams` 包含 `userSearchType`、`isAdvSearch`、`selectValue[]`、库范围、排序以及高级检索字段。响应 `data.totalCount`、`data.datas[]`，列表主键是 `cpws_al_id`。[请求构造](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/client.py#L233-L304) |
| `/cpwsAl/content` | `POST`；`{"gid": "<cpws_al_id>"}` | 获取案例详情。源码按 `data.data` 解包，读取 `cpws_al_title`、`cpws_al_type`、`cpws_al_no`、案号、法院、裁判日期、关键词，以及裁判要点、基本案情、裁判结果、裁判理由、关联法条等 HTML 字段。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/server.py#L152-L168) |
| `/user/getUserInfo` | `POST`；`{"state": ""}` | 设置或检查 Token 时验证登录态，读取 `data.userId`、脱敏手机号等。[调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/server.py#L515-L540) |
| `/common/getXmlToTree` | `GET`；`xmlName=...`，可选 `nodeId=...` | 获取高级检索下拉选项树。六个映射为 `cpal_sort_new1_id.xml`、`cpal_casesort_id.xml`、`cpws_fyjb_id.xml`、`cpal_slcx_id.xml`、`cpal_fcourt_id.xml`、`cpal_wsxz_id.xml`。[映射与调用](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/server.py#L18-L26) |

七类左侧聚类接口均由统计工具并发 POST，复用基础搜索体；除案例类型外，其他请求在 JSON 根级增加 `pdh:"0"`：

```text
/cpwsAl/cpwsAlTypeNextLeftCluster
/cpwsAl/sortNextLeftCluster
/cpwsAl/keywordNextLeftCluster
/cpwsAl/fyjbNextLeftCluster
/cpwsAl/slfyNextLeftCluster
/cpwsAl/slcxNextLeftCluster
/cpwsAl/yearNextLeftCluster
```

源码一次并发七次请求并按各响应 `data` 数组格式化。[统计工具实现](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/server.py#L183-L226)

### 3.3 搜索字段

普通检索的 `selectValue` 可选：`qw` 全文、`title` 标题、`albh` 案例编号、`cprq` 裁判日期、`keyword` 关键词、`jbaq` 基本案情、`cply` 裁判理由。[字段映射](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/client.py#L23-L31)

高级检索由 `isAdvSearch:"1"` 触发，源码可构造标题、内容、案例编号、案号、关键词、案由、案件类型、法院级别、审理程序、审理法院和文书类型字段；文档将这些条件描述的为 AND 关系。[请求构造](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/client.py#L256-L304)

### 3.4 导出与文档中未使用的接口

案例导出工具逐页调用 `/cpwsAl/search`，再对每条 `cpws_al_id` 调用 `/cpwsAl/content`，把 JSON 里的 HTML 清洗后写入 Obsidian Markdown；没有下载官方原始文书文件。[单条与批量导出](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/server.py#L396-L475)

参考文档还列出 `getGroupDatas`、`indexTongji`、`contentTop10`、`contentDownload` 及点赞、收藏、笔记等接口，但当前 MCP 的客户端和服务端源码没有调用它们。[项目参考文档](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/references/api-reference.md#L315-L419)

## 四、对自建离线桌面应用的可用性判断

### 可以直接借鉴的部分

- 法规端的最小闭环很明确：`search/list` 找 `bbbs` → `flfgDetails` 取元数据/版本树 → `download/pc` 取签名 URL → 下载原文件 → 本地解析。还需要 `enumData` 获得过滤代码。
- 法案检索与全文下载是两步；只保存详情结构树不会得到条文正文。
- 案例端 `search` 的结果字段稳定地提供了检索所需元数据，`content` 返回的数据也足以自行生成结构化本地记录，无需依赖该项目的 Obsidian 输出。
- 两个数据源的适配应完全分开，不应抽象成一个看似相同的“法律 API”。

### 不建议复用或照搬的部分

1. **案例库没有公开 API 契约。** 项目依赖真实用户登录态，接口、字段、令牌和网页流程都可能变化，不能承诺稳定更新。
2. **TLS 校验被关闭。** 案例客户端使用 `TCPConnector(ssl=False)`，枚举请求使用 `httpx.AsyncClient(verify=False)`；这会削弱对中间人攻击的防护，自建客户端不得复制。[客户端连接配置](https://github.com/moyupeng0422/legal-tools/blob/ffdbd08253a6c910fc98fed0ec2f06718e442eaa/人民法院案例库MCP/scripts/client.py#L128-L145)
3. **凭据保存不安全。** 登录脚本和环境变量方案会把账号密码、短令牌和较长期会话令牌写入 `.env`、`tokens.json` 或浏览器数据目录，没有看到系统密钥库或加密存储。
4. **自动登录不适合作为产品基础。** 代码依赖页面选择器、模拟输入和浏览器自动化，并包含反自动化设置；既脆弱，也可能与站点条款或访问控制冲突。个人桌面应用不应代存法院账号密码或绕过验证码/反自动化机制。
5. **导出逻辑含业务假设。** 法规导出依赖外部 Pandoc，失败时只生成目录骨架；案例导出按项目自己的规则分类，不等同于官方结构。可以借鉴思路，不能把这些规则当作权威元数据。

### 推荐接入结论

- **法规**：可做一个默认关闭的实验性连接器，先实现“检索、详情、用户确认后下载、缓存原文”。保留来源 URL、`bbbs`、下载时间和文件哈希；任何端点失败都只能标记本次同步失败，不能覆盖已有版本。
- **案例**：继续采用“用户从官方正常下载到本地，再导入文件”的路径。若将来取得正式授权接口，再实现独立 `CaseSourceConnector`；不要把上述 Cookie 抓取逻辑、自动登录或明文令牌带入离线桌面应用。

本结论只评价该仓库的接口使用与工程风险，不判断相关站点条款或数据授权在法律上的最终结果。
