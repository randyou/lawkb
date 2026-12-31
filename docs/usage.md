# LawKB 使用指南

[下载与首次使用](../README.md) · [校验、升级与回滚](release-notes-v0.2.1.md)

## 桌面工作区

将工作区与程序分开保存。打开「设置 → 工作区与资料」选择目录。导入后核对版本和生效日期，确认索引已就绪。若找不到预期结果，先查看筛选条件，再检查待索引数量，最后核对原文是否可提取。扫描件需先完成文字识别。

调优时一次只改一个参数，用同一组问题比较命中来源和拒答变化。恢复预设前记录要保留的自定义值。调整生成模型不能补齐缺失的原文。

## CLI 常用操作

以下命令在 CLI 解压目录使用，假设已完成首页的演示。将下方路径替换为首页打印的演示目录。备份和恢复请分别选择尚不存在的目录。

~~~sh
demo="/path/to/lawkb-demo"
./bin/lawkb-cli --workspace "$demo/kb" index status
./bin/lawkb-cli --workspace "$demo/kb" index verify
./bin/lawkb-cli --workspace "$demo/kb" search "合同样例" --authority all --json
./bin/lawkb-cli --workspace "$demo/kb" search "合同样例" --retrieval lexical-only --explain
./bin/lawkb-cli --workspace "$demo/kb" backup create "$demo/backup"
./bin/lawkb-cli --workspace "$demo/restored" backup restore "$demo/backup"
./bin/lawkb-cli --workspace "$demo/restored" index rebuild
~~~

恢复目标必须是新的目录。批量导入请先阅读[语料来源与字段映射](china-laws-corpus-import.md)，用 `import-corpus --dry-run` 检查后再导入。使用 `ask --help` 查看生成参数，远端请求需显式授权。反馈问题时请移除个人路径、密钥、真实案情和原始文档。

## 从源码开发

~~~sh
cargo build --locked -p lawkb-worker -p lawkb-cli
cargo build --locked -p lawkb-desktop --features gpui-ui
cargo test --workspace --locked
python -m unittest discover -s tools -p "test_*.py"
~~~

源码构建与带运行库和模型的便携包不同。参见[分产品构建说明](split-products-development.md)、[依赖及许可](sbom-and-licenses.md)与[贡献流程](../CONTRIBUTING.md)。
