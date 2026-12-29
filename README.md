# Hatsune

类 Typora 的高性能、本地优先、跨平台 Markdown 编辑器，Rust 实现（GPUI 0.3 + 纯 Rust 渲染管线）。

## 架构概览

| Crate | 职责 |
|---|---|
| `hatsune-core` | 工作区生命周期、单实例锁、文件树、`.hatsune/` 元数据、标签虚拟筛选、实时原子保存、崩溃恢复 journal、文件监听、外部文件转换 |
| `hatsune-markdown` | `comrak` + Typora 扩展解析（front matter、`[TOC]`、数学、图表围栏、脚注、高亮/上下标、emoji、CJK 强调、源码字节区间映射） |
| `hatsune-render` | 主题 token、块布局与虚拟滚动、`katex-native` 数学渲染、`merman` 图表与 `flow`/`sequence` 转译、`tree-sitter` 代码高亮、`resvg` SVG 栅格化、内存+磁盘 LRU 缓存 |
| `hatsune-ui` | GPUI 0.3 视图层、`AppState`、`ropey` 编辑缓冲、所见即所得/源码/阅读模式、IME、输入规则、表格编辑、查找替换、全文搜索、`nucleo` 快速打开与命令面板、光标与滚动动画 |
| `hatsune-app` | 桌面入口、CLI（`--workspace`、`--file`、`--theme`、`--mode`、`--screenshot`、`--wait-render`、`--exit-after-shot`） |
| `hatsune-testkit` | 测试夹具、像素级视觉回归对比（16×16 区块阈值 + diff 图）、截图 harness |

## 开发与测试

需要 Rust ≥ 1.101。

```bash
# 运行（macOS 不需要安装 Xcode 的 Metal 工具链）
cargo run -p hatsune-app -- --workspace fixtures/workspace-sample

# Linux 构建 GPUI 桌面端前先安装系统依赖（Vulkan/Wayland/X11/字体）
bash scripts/setup-linux-deps.sh

# 全量测试（桌面 GPUI 完整构建）
cargo test --workspace

# 无头/无系统图形开发库环境下运行全部核心、解析、渲染、状态与 E2E 测试
cargo test --workspace --no-default-features

# 生成视觉截图（写入 out/visual/）
bash scripts/check-visual.sh
```

应用内按 `Cmd/Ctrl+Shift+P` 打开命令面板，可以看到全部命令和快捷键；自定义快捷键写在 `config.toml`。

- 设计文档：[docs/README.md](docs/README.md)
- 多端打包配置：`packaging/{linux,macos,windows}/`
