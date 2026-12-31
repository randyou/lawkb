# 多版本引用、主题/缩放和原文 UIA 验收

在 Windows 独立 QA 桌面使用真实导入/重建的虚构资料库，合成同标题两版本记录，不使用用户真实资料或声称提供法律意见。驱动 EXE SHA-256 `3acae51fbbe4012774604ddf5075437a053665cbe06013b85a984144284d9b02`，Rust 内容与 a879fc4 相同。显式不同外部版本 ID、旧版废止/现行有效及适用起止日期，公共 CLI 检索 all 的前两条是两个版本正文，effective-only 排除废止版本，`show` 提取独立完整原文/版本/块/来源/效力作为预期。现实现按外部记录生成独立 Work ID；不能将本测试说成同一 Work 版本关联或法律真实条文验收。

- 浅色 1440x920、暗色 780x860：真实检索的折叠与展开状态均显示完整版本 UUID 与效力，前后原文精确绑定独立 version/block；F6 进入引用、Enter 打开、Esc 返回原引用。8 帧隔离窗口实采。
- 200% 高对比度 1440x920：首次测试点击视口外详情按钮未展开，原失败保留；在同二进制另一次正常滚动后，真实展开/收起、F6/Enter、前后切换与 Esc 共 8 项通过，版本长 UUID 在视口中可换行且原文可滚动；5 帧新截图，未将首轮失败冒记为通过。首轮及复验分别见本地临时 `.tmp/version-reader-v020/driver-capture.json`、`contrast-retry.json` 与截图目录。
- 固化 `tools/smoke_versioned_reader.py --native-uia` 在另一干净临时工作区完整运行退出 0。Windows 原生 Accessibility API 验证 Title/Heading、完整 TextPattern、字符导航、非焦点正文、前后翻页/重开稳定 ID；额外断言同一正文对应的版本/块/来源/权威状态标签唯一且准确。保存两条合成笔记、返回和设置焦点也通过。完整日志 `.tmp/version-reader-regression-v020.log`。这不等于实际真人读屏语音。
- 桌面原生 workflow 新增跨三端回归入口；尚未公开推送或运行。

局部实测关闭引用区域多版本身份显示与三种窗口样本回归。不关闭真实法律语料的同 Work 版本归并、完整字体/逐像素验收、真人 NVDA/VoiceOver/Orca 或最终同候选三端签名/生命周期/冻结评测。
