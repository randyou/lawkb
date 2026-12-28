# Windows 本地图标预览

基线 7a56456 加本次品牌改动，普通 gpui-ui 调试构建。未签名的独立预览包复用了 54db422 本地预览的 worker、ORT 和离线资源。没有运行模型。桌面 EXE SHA-256 为 d3097f85c2e7f41cda9a3be5def6153b5624e4bf305a80969fabc8c26403f28e。

- 品牌资源测试 4 项、Windows 清单与图标测试 10 项通过。普通构建和包内 EXE 逐字节相同。包校验覆盖 8 个组件、16 个文件和 11 个声明产物。
- 图标组 1 的 10 层与源 ICO 一致。ExtractIconExW 在旧 54db422 预览返回 0，在新包的索引 0 返回两个有效句柄。DPI、权限、兼容性和 16 MiB 栈通过。GNU 链接器警告 multiple non-default manifests，最终清单未声明 longPathAware。
- test_split_products_have_isolated_payloads_on_three_platforms 在 Windows 通过。覆盖 macOS 应用包图标与 Info.plist、Linux SVG 和启动器；Linux 软链接使用测试替身。
- 未验证前台窗口、任务栏、原生 macOS Dock、Linux 启动器显示和签名后图标。保留同版安装、升级、回滚、无障碍与评测门禁。
