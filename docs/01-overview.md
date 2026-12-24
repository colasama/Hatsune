# 01 · 方案总览与技术选型

> 项目代号 **Hatsune** · 目标：类 Typora 的高性能、本地优先、跨平台 Markdown 桌面编辑器，Rust 实现。
> 选型核实时间：2026-12（crates.io 版本号为当日实测）。

## 1. 产品定位

**把文件夹当作笔记本，把 `.md` 当作唯一真相。**

- **本地优先**：工作区就是一个普通文件夹，所有内部文件都是任何工具都能直接读取的 `.md`；元数据集中在工作区根目录的 `.hatsune/` 下，不改写笔记内容。
- **高性能**：原生单进程 + GPU 渲染，编辑路径上没有 WebView、没有 JS 运行时；大文档按块虚拟化、增量解析，数学与图表异步渲染后按内容哈希缓存为位图。
- **克制的界面**：不加多余的标题、说明和二级标签。结构由布局表达——侧栏是文件树与标签点，标签栏是文件，外部文件只在文件名旁有一个小箭头标志。
- **多端**：Windows / macOS / Linux 三桌面端为正式目标（M1–M6）；Web（GPUI 的 WASM 后端，只读/轻编辑）列为远期实验项（M7）；移动端不在承诺范围。

## 2. 功能范围（需求 → 设计）

| 需求 | 设计要点 | 详见 |
|---|---|---|
| 用户先选保存文件夹，之后软件内创建的文件都放这里 | 启动进入欢迎页选择文件夹；工作区 = 普通目录 + `.hatsune/`；"新建文件"只允许落在工作区内 | 02 §4、04 |
| 支持打开外部文件（有小标志），可转换为内部文件 | `DocumentOrigin::Internal \| External`；外部文件出现在编辑器与侧栏"外部"分组，文件名旁一个小箭头图标；右键或命令面板"转换为内部文件"把文件移入工作区并迁移元数据 | 02 §7 |
| 记录最后打开时候的样子，实时保存 | `.hatsune/session.json`（标签页、激活项、光标、滚动、侧栏宽度与展开状态、标签筛选、窗口几何）+ 250 ms 防抖原子写 + 崩溃恢复 journal | 02 §5、§6，04 |
| 默认文件夹树状组织；也可分类打标、按标签筛选（不改变目录组织） | 文件树 = 真实目录；标签是纯元数据（`workspace.json`），筛选是只读虚拟视图，从不移动/重排磁盘文件 | 02 §3、§4 |
| meta 元信息保存在文件夹根目录，内容仍按 `.md` 保存 | `.hatsune/workspace.json`、`.hatsune/session.json`、`.hatsune/{assets,cache,recovery}`；`.md` 原文不做任何改写，YAML front matter 原样保留 | 04 |
| 完全兼容 Typora 语法（数学、图表等） | comrak + Typora 扩展预处理；数学 katex-rs + katex-native；图表 merman；代码 tree-sitter；完整兼容矩阵 | 05 |
| 编写较完整的测试文档，通过截图验证表现 | `fixtures/docs/` 全语法测试文档 + 解析快照 + GPUI 无头渲染截图 + 像素 diff + 人工复核 | 06 |

## 3. 框架选型

### 3.1 候选对比（2026-12）

| 框架 | 版本 | 渲染方式 | 平台 | 优势 | 短板 | 结论 |
|---|---|---|---|---|---|---|
| **GPUI**（Zed） | 0.3.0，Apache-2.0 | GPU：Metal / DirectX 11 / wgpu / WASM | macOS、Windows、Linux、FreeBSD、Web(WASM)；iOS 实验 | 性能上限最高；与编辑器类应用天然契合（`shape_text`/`StyledText`/自绘 Element、虚拟化列表）；自带 headless 视觉测试渲染（Linux 用 wgpu）；gpui-component 1.1（Apache-2.0，75+ 组件：编辑器、Dock 面板、Markdown TextView、虚拟列表）精确锁定 `gpui =0.3.0` | 无内置富文本 WYSIWYG，需自研；API 仍处 0.x 演进期；Linux 需 Vulkan 加载器（可用 wgpu GL 后备） | **主选** |
| **CPUI**（DEEIX-AI） | 0.4.3，Apache-2.0 | **纯 CPU** 软件渲染（softbuffer/winit + HarfRust/Skrifa/zeno），只重绘变化区 | macOS、Windows、Linux；iOS/Android 实验；浏览器非目标 | 无 GPU 依赖、内存低（空闲 800×600 约 28 MB）、`cpui-test` 内置字体的确定性截图测试；即时模式与"应用数据归自己"的架构契合 | 2026-11 才建仓，极年轻；无富文本/代码编辑器组件（仅 Textarea）；每帧重建全部声明控件，重内容区需严格虚拟化；无 Web 路径 | 备选外壳（详见 [08-cpui-vs-gpui.md](08-cpui-vs-gpui.md)），M0 做对照验证 |
| Tauri 2 | 2.x | 系统 WebView | 全桌面 + 移动 | 生态最成熟；Typora 级 WYSIWYG 可直接用 CodeMirror 6 / Milkdown / ProseMirror + KaTeX + Mermaid.js，语法兼容最快达标 | 编辑与渲染依赖 WebView/JS 运行时，与"高性能、纯 Rust"目标相悖；Linux 依赖 WebKitGTK；三端渲染细节不一致 | 备选方案 B（仅在 M4 自研 WYSIWYG 成本失控时启用） |
| Dioxus | 0.7.x | WebView（Blitz 渲染器可选） | 全端 | Rust 写组件，体验接近 React | 桌面端仍以 WebView 为主；富文本编辑同样靠 JS 生态 | 不优先 |
| Iced | 0.14.0 | wgpu | Linux/macOS/Windows/Web | 纯 Rust、架构稳定、社区完整（COSMIC 在用） | 富文本编辑、IME、复杂文本布局需要大量自建；与 GPUI 比无编辑器先例 | 不选 |
| Floem | 0.2.0 | GPU（vger/tiny-skia） | 三桌面 | Lapce 的编辑器组件是其强项 | 社区小、文档少，组件需自建 | 不选 |
| Makepad | 1.0.0 | GPU，含 Web | 多端 | 图形能力强 | 声明式 DSL 陡峭，文本编辑控件不成熟 | 不选 |
| egui | 0.3x | GPU | 全端 | 上手最快 | immediate 模式对长文档文本编辑不友好，产品质感不足 | 不选 |
| Slint | 1.x | 自绘 + DSL | 多端含嵌入式 | 声明式、工具好 | 富文本能力弱；商业/开源许可需注意 | 不选 |

### 3.2 推荐方案：GPUI 0.3 + gpui-component 1.1 + 纯 Rust 渲染管线

选择理由：

1. **性能**：原生 GPU 渲染、单进程；文本 shaping 交给 GPUI 文本系统（`shape_text`/`StyledText`/`TextRun`，支持粗体、斜体、下划线、删除线、背景色、字重/字体切换），数学/图表渲染成图片后复用 GPUI 图像绘制。
2. **三端一致**：同一套引擎覆盖 macOS/Windows/Linux；Linux 后端当前走 wgpu，配 `wayland` / `x11` 两个特性；`gpui_visual_tests` 在 Linux 上已有 wgpu 无头渲染路径，可直接用于我们的截图验证。
3. **许可友好**：`gpui` 与 `gpui-component` 均为 Apache-2.0（注意：Zed 自家 `gpui` 之上的组件 crate 是 GPL，不能用于闭源；gpui-component 没有这个问题）。
4. **不嵌 WebView**：数学（katex-native → resvg）与图表（merman → SVG → resvg）都是纯 Rust 的本地渲染，不引入浏览器内核，启动与滚动没有 JS 开销。

需要接受的代价与对策：

| 风险 | 对策 |
|---|---|
| GPUI API 仍快演进（0.x） | 所有 GPUI 依赖收口在 `hatsune-ui` 一个 crate；`Cargo.toml` 精确锁版本；升级单独提交 |
| gpui-component 1.1 的默认特性是 `gpui-pre`（跟随 gpui 预发布快照） | 接入时先核对 feature 组合（必要时 `default-features = false` 按需启用）；组件仅按需取用，核心编辑区自研，不把命脉绑在它的编辑器上 |
| 无内置 WYSIWYG 富文本编辑器 | 自研"块级 WYSIWYG"：非激活块渲染排版样式，激活块显示 Markdown 源码（Typora 的混合模式）；分阶段交付：先源码编辑 + 预览（M2–M3），再做块级 WYSIWYG（M4） |
| 自研 WYSIWYG 工作量失控 | 备选方案 B：编辑区内嵌 WebView（CodeMirror 6 + KaTeX + Mermaid.js），外壳与工作区逻辑完全复用 `hatsune-core`（core 不依赖 UI，随时可换壳） |
| 图表渲染与官方 mermaid.js 存在细节差异 | merman 采用 Mermaid 12.4.1 兼容模式 + parity SVG；超出支持范围时显示原始代码块与错误横幅，不静默失败 |
| 数学个别用例与 KaTeX 有偏差 | katex-native 官方基准 120 例中 114 例 ≥0.90 重合度；已知缺失（`\mapsfrom`、`\reflectbox`、`\begin{CD}`）在渲染层给出降级样式；保留 `katex`（QuickJS 绑定）作为可切换兜底实现 |
| Rust 工具链：本机 1.93.1，merman 0.13 要求 ≥1.95 | M0 第一步 `rustup update stable` 并在 `rust-toolchain.toml` 固定最低版本 |

### 3.3 关键依赖清单

| 领域 | crate | 版本（2026-12） | 说明 |
|---|---|---|---|
| UI 框架 | `gpui` + `gpui_platform` | 0.3.0 | Linux 启用 `wayland`、`x11` 特性 |
| 组件层（按需） | `gpui-component` | 1.1.0 | 编辑器（源码模式/语法高亮）、Dock、虚拟列表、Markdown TextView（仅作参考/辅助） |
| Markdown 解析 | `comrak` | 1.4.0 | CommonMark 100% + GFM；内置 `math-dollars`/`math-latex`/`highlight`/`subscript`/`superscript`/`footnotes`/`alerts`/`header-attributes`/`fenced-code-attributes` 扩展；提供 sourcepos（默认按字节，`sourcepos-chars` 可选） |
| 文本缓冲 | `ropey` | 1.x | 编辑缓冲、事务式 Undo/Redo、增量定位 |
| 数学 | `katex-rs` 0.4 + `katex-native` 0.1 | — | katex-native 0.1 配套 katex-rs 0.3（经 `katex_native::katex` 重导出），Rust ≥1.88；输出 SVG/显示列表，`raster` 特性经 resvg 栅格化；内嵌 KaTeX 字体（OFL） |
| 数学兜底 | `katex` | 0.4.6 | QuickJS 绑定真正的 KaTeX，仅作特性开关兜底 |
| 图表 | `merman` | 0.13.1 | 纯 Rust headless Mermaid（35 种图，Zed 已采用为 Rust 后端）；Apache-2.0/MIT；`render_svg` 或 `render_png` |
| 图表备选 | `mermaid-rs-renderer` | 0.3.1 | 23 种图，自带 resvg 转 PNG |
| SVG 栅格化 | `resvg` / `usvg` | 0.51.0 | 数学、图表、内联 SVG 统一转为位图 |
| 代码高亮 | `tree-sitter` 系列 | — | 经 gpui-component 的 `InputHighlighter` 或自建；M3 实现 |
| 文件监听 | `notify` | 9.0.1 | 工作区与外部文件变更检测 |
| 模糊匹配 | `nucleo` | 0.5.0 | Ctrl+P 快速打开、命令面板 |
| 序列化 | `serde` / `serde_json` / `toml` | — | 元数据与配置 |
| 图像处理 | `image` | 0.25.x | 截图编码、图片加载 |
| CLI | `clap` | 4.x | `--screenshot` 等测试参数 |
| 测试 | `insta`、`tempfile`、`proptest` | — | 快照、临时工作区、属性测试 |
| 错误 | `thiserror`（core）/ `anyhow`（app 边界） | — | — |

## 4. 关键决策记录（ADR 摘要）

| # | 决策 | 理由 |
|---|---|---|
| D1 | UI 框架选 GPUI 0.3 | 性能、三端、编辑器契合、许可 |
| D2 | 纯原生渲染，不嵌 WebView | 性能与启动速度；数学/图表均有纯 Rust 方案 |
| D3 | Markdown 原文是唯一真相，元数据只存 `.hatsune/` | 文件可被任意工具读写；不产生格式漂移 |
| D4 | 标签是元数据，不是目录 | 需求明确"筛选不改变文件夹组织"；一个文件多标签靠元数据天然支持 |
| D5 | 原子写 + 恢复 journal 实现"实时保存" | 防半写、防崩溃丢字，且不依赖云 |
| D6 | 外部文件不自动复制进工作区 | 尊重用户意图；"转换为内部文件"是显式动作 |
| D7 | 数学/图表按（源码, 字号档, 缩放档, 主题色）哈希缓存为位图 | 避免每帧重排版；大文档虚拟滚动时只渲染视口 |
| D8 | 标签筛选是只读虚拟视图 | 不改目录、不改文件 meta 以外的任何东西 |
