# Hatsune 设计方案

类 Typora 的高性能、本地优先、跨平台 Markdown 编辑器，Rust 实现。

| 文档 | 内容 |
|---|---|
| [01-overview.md](01-overview.md) | 产品定位、功能范围、框架选型对比与推荐结论、关键依赖 |
| [02-architecture.md](02-architecture.md) | 分层架构、模块职责、编辑模型、实时保存、会话恢复、外部文件、标签系统 |
| [03-directory-structure.md](03-directory-structure.md) | 仓库目录结构、crate 划分、运行时工作区目录结构 |
| [04-workspace-format.md](04-workspace-format.md) | `.hatsune/` 元数据与会话文件格式、全局配置、并发与迁移 |
| [05-markdown-compat.md](05-markdown-compat.md) | Markdown 管线、Typora 语法兼容矩阵、数学/图表/代码渲染方案 |
| [06-testing.md](06-testing.md) | 测试金字塔、测试文档清单、截图验证流程、本机（WSL2）环境准备 |
| [07-roadmap.md](07-roadmap.md) | 里程碑 M0–M7、验收标准、风险与对策 |
| [08-cpui-vs-gpui.md](08-cpui-vs-gpui.md) | CPUI 0.4 与 GPUI 0.3 的技术选型对比、性能数字解读、M0 对照验证与切换条件 |
