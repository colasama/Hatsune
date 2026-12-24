# 07 · 路线图与风险

## 里程碑

### M0 · 脚手架与可行性验证

- `git init`（已完成）、workspace 骨架（6 个 crate 空壳可 `cargo check`）、`rust-toolchain.toml`、CI 雏形、`scripts/setup-linux-deps.sh`。
- `rustup update stable`（≥1.95）；确认 GPUI 0.3 在本机 WSL2 的构建与运行：Vulkan 适配（lavapipe/dzn）或 wgpu GL 后备。
- 跑通 `gpui_visual_tests` 的无头路径：`Window::render_to_image()` 输出一张 PNG 并用 `image` 保存。
- 跑通 `hatsune --screenshot` 真实窗口路径（Xvfb）作为后备。
- **CPUI 对照验证**（见 [08-cpui-vs-gpui.md](08-cpui-vs-gpui.md) §6）：同一场景（1280×800@2x、中文 + 公式位图 + 1000 块列表）分别用 GPUI 0.3 与 CPUI 0.4 写最小原型，记录启动、内存、输入/滚动帧耗时、无头截图可行性与文本 API 工作量，按切换条件决定是否维持 GPUI。
- **验收**：`cargo test --workspace` 全绿；GPUI 无头截图与 Xvfb 截图各产出 1 张可读 PNG；CPUI `cpui-test` 产出 1 张基线 PNG；对照记录写入文档；`cargo clippy -D warnings` 通过。

### M1 · 工作区核心（无 UI）

- `hatsune-core` 全量：workspace 创建/打开、单实例锁、文件树扫描与排序、元数据读写（保留未知字段）、标签定义与筛选、原子自动保存 + 冲突检测 + 恢复 journal、会话读写与恢复容错、外部文件与"转换为内部文件"。
- **验收**：02/06 §4 中的 core 流程测试全部先写后过；proptest 不变量通过；一个只依赖 core 的 CLI 示例可演示"建工作区 → 新建 → 编辑保存 → 恢复"。

### M2 · 编辑器 MVP（可用）

- 欢迎页（选择文件夹 / 打开文件）、主窗口布局、文件树侧栏（新建/重命名/删除/移动/右键菜单）、标签栏、标签筛选条、源码模式编辑（优先复用 gpui-component `EditorState`，其不可用则自建）、自动保存状态圆点、会话恢复、外部文件标志与转换命令。
- `hatsune-app` CLI：`--workspace`、`--file`。
- **验收**：06 §4 流程 1–4、6、7 在 `#[gpui::test]` 下通过；手动：打开示例工作区、新建文档、输入、杀进程、重启后内容与视图恢复。

### M3 · 阅读视图与语法渲染

- `hatsune-markdown` 全量（comrak 选项、预处理、转译器、TOC、emoji、span 映射）；`hatsune-render`：数学、图表、代码高亮、图片、SVG。
- 编辑器出现"阅读视图"（渲染态，M3 暂不做块内编辑）：先以"预览面板/切换"形态呈现，块级虚拟滚动就位。
- 测试文档 01–04、06 完成；无头视觉基线建立（welcome、typora-showcase、math、diagrams、code、edge）。
- **验收**：全部 `expectations` 断言通过；数学/图表无意外错误；视觉基线人工复核通过；性能预算（解析、公式渲染）达标。

### M4 · 块级 WYSIWYG 编辑

- 激活块源码态 / 非激活块渲染态的混合编辑；块内光标、选区、IME（中文输入必测）；输入规则（`# `、`- `、``` 等）；任务复选框；表格网格编辑基础。
- 虚拟滚动 + 增量解析打磨；大文档（05-large）纳入性能场景。
- **验收**：IME 在 Linux（fcitx5/ibus 环境或至少确认事件路径）与 Windows 上的人工测试记录；`05-large.md` 打开与滚动达到预算；所有编辑操作后保存内容与输入逐字节一致。

### M5 · Typora 兼容收尾与打磨

- `[TOC]` 跳转、脚注交互、图灯箱、错误呈现统一、flow/sequence 转译边界用例、公式编号/引用、宏、网络图片可选、图片粘贴。
- 命令面板、Ctrl+P 快速打开（nucleo）、快捷键、主题（浅/深/跟随系统）、打字机滚动（可选）、字数统计。
- 标签手动排序、置顶、标签颜色；重命名时更新相对链接（可取消）。
- **验收**：05 兼容矩阵中级别为"完整/转译"的每一行都有对应测试文档段落与截图；视觉基线覆盖 §3.3 场景清单全部。

### M6 · 多端发布

- Windows / macOS 构建与打包、文件关联、平台快捷目录、字体回退策略；Linux AppImage/deb 之一。
- **验收**：三平台 `cargo test` 与构建通过；打包产物可打开示例工作区。

### M7 · 远期（非承诺）

- Web 端（GPUI WASM 后端，只读/轻编辑，工作区走 File System Access API 或导入导出）。
- 多窗口、导出 HTML/PDF、插件/脚本。

## 风险与对策

| 风险 | 概率 | 影响 | 对策 |
|---|---|---|---|
| WSL2 无 Vulkan ICD，GPUI 无法出图 | 中 | 阻塞 M0 截图验证 | lavapipe 软件 Vulkan → wgpu GL + Xvfb → Windows 侧运行 → 仅保留 core 测试；M0 首先验证 |
| GPUI 0.3 API 不稳定 / gpui-component `gpui-pre` 特性冲突 | 中 | 返工 | 版本精确锁定；GPUI 只出现在 `hatsune-ui`；组件按需取用，核心编辑区不依赖第三方编辑器 |
| 块级 WYSIWYG 与 IME 复杂度超预期 | 高 | 进度 | M2 先交付可用的源码编辑 + 自动保存（产品已可用）；WYSIWYG 按块渐进（段落/标题 → 列表 → 表格）；保留 Tauri/WebView 备选方案 B |
| Mermaid 与 mermaid.js 视觉差异 | 中 | 兼容性观感 | merman parity 模式；测试文档中固定图类型做基线；无法渲染时明确提示 |
| KaTeX 个别语法不支持 | 低 | 少数公式 | 记录已知缺口；错误样式不影响其余内容；`katex`（QuickJS）兜底开关 |
| 大文档性能（每块布局/全量解析） | 中 | 体验 | 块级虚拟滚动 + 增量解析 + 图像缓存；M4 有基准与 05-large 场景兜底 |
| 中文/emoji 宽度与换行错误 | 中 | 版面 | 早期就用中文测试文档与 CJK 字体做视觉基线 |
| 元数据与外部修改竞争（多个程序改同一文件） | 中 | 数据丢失 | 写前哈希/时间戳对比 + 冲突状态 + recovery journal；属性测试覆盖 |
| 跨平台路径/大小写/符号链接差异 | 中 | 标签元数据错位 | 路径统一 POSIX 存储 + 规范化比较；Windows 专项测试（M6 前补） |
