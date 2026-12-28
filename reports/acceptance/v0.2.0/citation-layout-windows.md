# 引用列表与原文封面验收

Windows 隔离桌面，合成资料。驱动版 SHA-256 为 c5393ce451b168af11667dda6befd0c0b5ac2a893732c4c4183345c5160fb5cd。普通本地未签名包桌面 EXE 为 44db28243878a9e7f4f6ad5cb836a6841047651b1761b53499462b31380b9860，复用 54db422 的 worker 和离线资源。

- 7 个界面状态采集完成。1440×920、96 DPI、100% 浅色，使用 python tools/check_chat_geometry.py <chat-synthetic-reader.png> --citations。原型分隔线 y 为 518、564，实窗为 447、493、539。行距均为 46 px。封面采样点 (1130,210) 均为 #DEEEE8。上一轮样本行距 93 px、底色 #E1F0EB，负例检查成功。会话行与封面左右边界检查通过。
- smoke_desktop_navigation 检查整行按钮范围、展开版本与节选标记，Enter 重开、Esc 返回及焦点循环。smoke_reader_zoom 验证 200% 原文、笔记、翻页及草稿隔离。smoke_chat_sessions 验证历史授权及会话草稿。三套通过。原始记录保留在本机 .tmp/citation-2/ 和 .tmp/citation-final-smoke_*.log。
- 普通包静态校验、图标 10 层、16 MiB 栈和隔离实启通过。见 dist/desktop-local-citation-v020/ordinary-launch.json。GNU 清单合并警告及 longPathAware 未声明仍待处理。
- 结果限上述样本。多版本真实资料、暗色与高对比度目检、真人读屏、全页像素级对齐及签名验收仍待完成。
