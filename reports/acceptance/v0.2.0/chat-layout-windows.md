# 聊天页与原文栏对照

在 Windows 隔离桌面上用合成资料检查 GPUI 实窗。基准为 docs/design/v0.2.0/01-chat.png。驱动版 SHA-256 为 f7ceb2d3c8e1968c602a7f6230ed1f214ce55008dc765e61fca0239ce5cd3bea。普通未签名 EXE 为 abd8fb74b05389f4ca8d067068db3fb601761db64344aa994478e6c04ccc41b4。两者使用 Windows SDK FXC，未调用外部生成服务。

- 驱动版采集 7 个状态，覆盖 1440×920 展开、收起、重新展开、检索、原文及 780×860 抽屉打开和返回。原始截图保留在本机 .tmp/chat-parity-4/。
- 96 DPI、100% 浅色下，用 python tools/check_chat_geometry.py <chat-synthetic-reader.png> 比较原稿与截图。选中行 y 为 [228, 270)，封面 x 为 [1090, 1417)。检查仅覆盖这四条边界。
- smoke_chat_sessions、smoke_desktop_navigation、smoke_settings_center 在独立桌面通过，包括历史授权、草稿、选区、焦点返回、跨重启和设置恢复。见本机 .tmp/chat-final-smoke_*.log。
- 普通包复用 54db422 本地 worker 和运行资源。包校验、10 层图标、清单与 16 MiB 栈通过。隔离副本使用相同启动入口，窗口响应并正常退出。见 dist/desktop-local-chat-v020/ordinary-launch.json。
- 合成记录保留真实校准提示、检索来源和上下文授权。仍需核对原文封面色、引用行密度、字体、暗色与高对比度、高倍缩放和真人读屏。GNU 清单合并警告和长路径声明仍待处理。未做全屏像素一致性或签名验收。
