# LawKB 品牌标识规范

[一页规范图](brand-sheet.png) · [可编辑规范页](index.html) · [完整资产目录](../../../assets/brand) · [桌面设计规范](../desktop-guidelines.md)

![LawKB 品牌组合、应用图标、色彩和字号](brand-sheet.png)

## 造型与读法

一本翻开的书是外轮廓。左页的留白组成 L，右页的切口和中间书脊组成 K，取自 Law 和 Knowledge。正式名称始终写作 **LawKB**。书形仅用于识别产品，不表示已通过审核、来源有效或法律结论成立。

在形状探索阶段使用内置 ImageGen 生成[概念草图的提示词](concept-prompt.md)。最终书形和字标重新绘制为独立路径，任何平台均可直接使用 SVG，无需安装字标字体。字标用固定轮廓，周围的中文与数字使用平台系统字体。此设计尚未进行商标近似性检索。

## 按使用位置选文件

|场景|文件|使用说明|
|---|---|---|
|首页、标题、演示文稿|[横式 SVG](../../../assets/brand/logo.svg) · [透明 PNG](../../../assets/brand/logo.png)|默认使用，PNG 为 1472 × 320|
|深色或单色|[反白 SVG](../../../assets/brand/logo-reverse.svg) · [反白 PNG](../../../assets/brand/logo-reverse.png) · [单色 SVG](../../../assets/brand/logo-mono.svg)|单色 SVG 内联时继承 `currentColor`。图片引用选用对应固定色版本|
|侧栏、窄标题区|[紧凑组合](../../../assets/brand/logo-compact.svg) · [反白](../../../assets/brand/logo-compact-reverse.svg)|保持字标可读，预览侧栏用 116 逻辑像素宽|
|竖向封面|[竖式](../../../assets/brand/logo-stacked.svg) · [反白](../../../assets/brand/logo-stacked-reverse.svg)|书形与名称沿中心对齐|
|仅图形|[绿色](../../../assets/brand/mark-green.svg) · [反白](../../../assets/brand/mark-reverse.svg) · [单色源文件](../../../assets/brand/mark.svg)|界面中独立书形至少 24 逻辑像素。首次出现须搭配可读名称|
|应用图标|[标准 SVG](../../../assets/brand/app-icon.svg) · [小尺寸 SVG](../../../assets/brand/app-icon-small.svg) · [PNG 目录](../../../assets/brand/png)|方形图标使用深绿底与白色书形。16、20、24 像素采用简化路径，32 至 1024 像素使用标准版|
|Windows|[lawkb.ico](../../../assets/brand/lawkb.ico)|10 档 PNG 图层。覆盖 [Windows 图标构造指南](https://learn.microsoft.com/en-us/windows/apps/design/style/iconography/app-icon-construction) 中的常用尺寸。适用于桌面 EXE 资源和快捷方式|
|macOS|[lawkb.icns](../../../assets/brand/lawkb.icns) · [无圆角 1024 源图](../../../assets/brand/apple-source-1024.png)|含 1× 与 2× 资源，按 [Apple 图标集分辨率说明](https://developer.apple.com/library/archive/documentation/GraphicsAnimation/Conceptual/HighResolutionOSX/Optimizing/Optimizing.html) 覆盖常见层级。方形源图为不透明底|
|Linux|[发行 SVG](../../../release/lawkb.svg)|与标准应用图标同步导出，沿用 `Icon=lawkb` 与 hicolor/scalable 入口|
|浏览器与分享|[favicon.ico](../../../assets/brand/favicon.ico) · [32 PNG](../../../assets/brand/favicon-32.png) · [180 PNG](../../../assets/brand/apple-touch-icon.png) · [1200 × 630 分享图](../../../assets/brand/og-image.png)|浏览器图标含 16、32、48 三档。触屏图标保留方形底供系统裁切|

## 排版、色彩与无障碍

- 书形宽度为 W。组合外侧留白至少 ¼ W。只等比缩放完整组合，禁止拉伸、旋转、加描边、阴影或渐变。图标方块内边距已在源图中定义。
- 标准字标建议高度不小于 16 逻辑像素。紧凑组合中字标最低 12 逻辑像素，组合宽度至少 70。空间不足时采用方形图标，产品名称仍须出现在窗口标题或相邻上下文中。
- 主色 `#126452` 沿用桌面 `primary`。字标墨色 `#1D2B29` 沿用 `text`。白色用于反白。浅色底 `#E1F0EB` 只承担选中提示等辅助作用。
- 名称只播报一次。独立 Logo 图片使用可访问名称“LawKB”。旁边已有产品名时将相邻图标标记为装饰。可操作图标按动作命名，例如“返回对话”。高对比度优先单色资源和系统色，不能用品牌绿单独表示状态。

## 维护与集成

编辑 [书形](../../../assets/brand/mark.svg)、[字标](../../../assets/brand/wordmark.svg)、[微型图标](../../../assets/brand/app-icon-small.svg) 三份路径即可。使用 [导出脚本](../../../tools/export_brand.cjs) 统一生成其余组合、位图、图标容器、Linux 发行 SVG 和一页规范图。脚本直接读取 SVG 的 path，保留源文件 viewBox，修改画布时同步调整脚本的组合参数。不要手工维护两个发行图标副本。

在仓库根目录复用桌面交互稿的 Playwright 临时环境和本机 Edge。可用 `BROWSER_PATH` 指定其他已有 Chromium 系浏览器。最后一步需要 Python 3 和 Pillow，检查每个容器的内嵌图层。

```powershell
npm.cmd install --prefix .tmp/design-v02 --ignore-scripts --no-audit --no-fund playwright-core@1.66.1 axe-core@4.14.1
$env:NODE_PATH = (Resolve-Path -LiteralPath .tmp/design-v02/node_modules).Path
node tools/export_brand.cjs
node docs/design/v0.2.0/check-preview.cjs --capture
python tools/check_brand_assets.py
```

README、[交互稿](../v0.2.0/prototype.html) 和桌面侧栏直接使用品牌素材。侧栏保留一个名为 LawKB 的图像语义节点，浅色与深色组合共用同一尺寸。

- Windows 在编译时由 crates/lawkb-desktop/lawkb.rc 将 ICO 嵌入 EXE 的图标组 1，供 GPUI 窗口与 Shell 使用。签名前执行 python tools/check_windows_desktop_manifest.py <EXE>，逐层核对尺寸、格式和内容。快捷方式图标引用该 EXE 的索引 0。
- macOS 应用包使用 Resources/LawKB.icns，Info.plist 的 CFBundleIconFile 与文件名一致。
- Linux 独立桌面包安装 hicolor/scalable/apps/lawkb-desktop.svg，启动器设置 Icon=lawkb-desktop。CLI 独立包不包含桌面资源。

签名成品仍须分别在任务栏、Dock、启动器和不同缩放环境中目检。已发布的 v0.1.0 附件保持不变。
