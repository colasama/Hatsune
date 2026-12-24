# 08 · CPUI 与 GPUI 技术选型对比

> 核实时间 2026-12-24。CPUI 数据来自 crates.io 0.4.3、cpui.io 文档与 GitHub 仓库；GPUI 数据来自 crates.io 0.3.0 与 gpui 仓库文档。
> 双方性能数字均为官方自报，测试条件见 §4，需在 M0 用同一台机器实测复核。

## 1. 结论先行

**维持 GPUI 0.3 为主选，CPUI 作为 M0 的对照验证候选。**

- Hatsune 的核心负载是**长文档连续输入、富文本块渲染、大图/公式位图、高 DPI 大窗口**，属于"键入密集 + 内容密集"型编辑器。GPUI 有 Zed 这个生产级编辑器先例、成体系的文本 API 和组件生态（gpui-component 1.1），风险主要落在"自研 WYSIWYG"而不是框架本身。
- CPUI 的强项是**轻量、无 GPU 依赖、极低内存、确定性截图测试**（`cpui-test` 内置字体 + 无子像素 + 固定时间），这两点对本项目的 WSL2 环境与截图验证需求非常有吸引力。但它 2026-11-28 才建仓，0.4.3 发布仅 3 天，没有富文本/代码编辑器组件，且**明确把"浏览器作为支持平台"列为非目标**。
- 切换条件写在 §6：如果 M0 实测发现（a）WSL2 下 GPUI 的 GPU 路径不可用/不稳定，或（b）CPUI 在 1280×800@2x 全宽重绘时帧耗时仍满足 16 ms 预算且文本编辑 API 够用，则重新评估。

> 说明：这里的 "CPUI" 指 crates.io 上的 `cpui`（DEEIX-AI/cpui，0.4.3），不是 "CPU/GPU" 的口误。

## 2. 两个框架是什么

| | **CPUI 0.4.3** | **GPUI 0.3.0** |
|---|---|---|
| 来源 | DEEIX-AI，2026-11-28 建仓，渲染器拆自 Winc | Zed Industries，Zed 编辑器所用 |
| 模型 | **即时模式**：`App::ui(&mut self, ui)` 每帧重建界面，控件返回结果（`if ui.button(..).clicked()`） | **保留模式 + 声明式**：`Entity<T>` 状态 + `cx.notify()`，混合即时元素（`div()` + 自定义 `Element`） |
| 渲染 | **纯 CPU 软件渲染**：softbuffer / wl_shm / DXGI flip model / IOSurface；HarfRust 塑形、Skrifa 字体解析、zeno 光栅化；只重绘与上一帧不同的区域，大重绘多线程；空闲不绘制 | **GPU**：Metal / DirectX 11 / wgpu；自带文本系统（`shape_text` / `shape_line` / `StyledText` / `TextRun`） |
| 平台 | macOS 13+、Windows 10+、Linux（glibc 2.28）已验证；iOS/Android 实验（模拟器/模拟器验证）；**浏览器明确非目标**（WASM 仅用于官网演示） | macOS、Windows、Linux、FreeBSD；**Web（WASM）**；iOS 实验 |
| 许可 | Apache-2.0 | Apache-2.0 |
| Rust | ≥1.89 | 跟随最新 stable（0.3.0） |
| 成熟度 | 0.4 系列，发布极快（0.3.0→0.4.3 仅 10 天，2026-12-12→12-21）；2.7k stars、166 forks、72 open issues；API 仍处高频变动期 | 0.3.0；Zed 生产使用多年；社区组件 `gpui-component 1.1`（精确锁定 `gpui =0.3.0`）、`gpui-kit` 等 |
| 设计目标（官方原话） | 面向"轻量桌面工具：设置面板、列表/表格工具、小编辑器与查看器"；非目标：GPU 后端、状态管理、最大控件集、浏览器平台 | 高性能编辑器级 UI 框架（Zed 的底座） |

## 3. 逐项对比（针对 Hatsune 的需求）

| 维度 | CPUI 0.4.3 | GPUI 0.3.0 | 对 Hatsune 的影响 |
|---|---|---|---|
| **文本编辑能力** | 有 `Text Input`（单行）与 `Textarea`（多行纯文本）；官网称 CJK/阿拉伯/希伯来/泰文正确渲染，支持输入法、选区、复制粘贴；无富文本、无代码编辑器、无文档模型；复杂编辑需在 `Canvas`/`Custom` 上自建 | 核心提供 `shape_text`/`shape_line`/`StyledText`/`TextRun`/自定义 `Element`（粗斜体、下划线、删除线、背景色、字重切换）；无内置富文本编辑器；`gpui-component` 提供 `EditorState`（tree-sitter 高亮、折叠、搜索，官方称约 5 万–20 万行量级），但同时说明它"不是全功能代码编辑器" | 两边都要自研 WYSIWYG；GPUI 的文本原语更完整、有 Zed 验证；CPUI 的 Textarea 不足以承载块级编辑 |
| **长文档/大量控件** | 即时模式每帧访问所有声明控件，成本随"声明数量"而非可见内容增长（官方数据：10 万行 `ui.scroll()` 文本 49 ms/帧 vs `ui.list` 0.01 ms/帧）；必须用 `ui.list`/`table`/`tree` 虚拟化并只声明可见内容 | 保留模式按需重绘；虚拟化靠自建（gpui-component 有虚拟列表组件） | 两者都能做虚拟滚动；CPUI 对"误用即卡"的约束更严格，需要纪律 |
| **富内容（公式/图表/图片）** | `Image`/`Canvas` 绘位图（自己解码一次成 `Bitmap`）；SVG 矢量可用几何绘制（cpui-icon 的思路）；无内置 SVG 栅格化，需 resvg → 位图 | `img()` 支持 `Arc<Image>`；SVG 同样需要 resvg 栅格化或转路径 | 我们的方案都是 resvg → 位图，**持平** |
| **大窗口高 DPI 重绘** | CPU 光栅化；官方基准（M4 Pro，2x）：1835×1162 全帧列表 0.60–0.64 ms，6k 全屏滚动 0.61–0.64 ms，全帧列表+亚像素 0.71–0.73 ms；截图中 800×600 每缓冲约 7.5 MB，1835×1162 空闲 53 MB / 重绘 118 MB | GPU 光栅化；同页基准（GPUI 0.2.2，Metal）：1835×1162 空闲 138 MB（峰值 252）/重绘 252–253 MB，120 fps，CPU 每帧 2.13–2.40 ms | CPUI 数字很亮眼，但其基准是"每帧只改一段文本"的小程序，**全窗口持续重绘（滚动整页文档 + 图片）未覆盖**；CPUI 自适应重绘区域，GPUI 用 GPU 兜底 |
| **内存/体积/启动** | 占用低：空闲 800×600 约 28 MB（预算 ≤30 MB）；hello 程序 2.97 MB；窗口可见 52–69 ms | 官方无同等口径数据；第三方基准约 52 MB（0.2.2，800×600 空闲）到 138 MB（大窗口） | 若以"轻量"为卖点，CPUI 明显占优；Hatsune 不是以体积为核心卖点 |
| **测试与截图验证** | `cpui-test`：无窗口驱动应用、按角色/名称查控件（走无障碍树）、指针/键盘输入、**内置字体（Inter + Geist Mono）无子像素**、时间可控、`assert_snapshot` 对比 PNG、`CPUI_UPDATE_SNAPSHOTS=1` 更新基线、按系统分目录存基线 | `#[gpui::test]` + `TestAppContext`/`VisualTestContext`；`HeadlessAppContext` + `current_headless_renderer` + `Window::render_to_image()` 输出 BGRA；Linux 无头渲染走 wgpu（**需要可用的 GPU 适配器**） | **CPUI 在此项胜出**：确定性、无需 GPU，恰好绕开本机 WSL2 没有 Vulkan ICD 的现实问题；GPUI 需要先装 `libvulkan1` + lavapipe 才能截图 |
| **中文与 IME** | 官网明示 CJK 渲染、输入法、选区、复制粘贴走系统接口；塑形用 HarfRust；另有 `word-break` 特性 | 文本系统 + 平台 IME 事件（Zed 的中文用户日常使用）；我们仍需实测 Linux/Windows 的 IME 组合输入 | 两者都需实测；CPUI 的宣称更具体，GPUI 的实战样本更多 |
| **多端** | 桌面三平台已验证；移动实验；**无 Web** | 桌面三平台 + FreeBSD + **Web(WASM)** + iOS 实验 | GPUI 覆盖我们 07 路线图的 M7 Web 远期项；CPUI 无此路径 |
| **生态/周边** | `cpui-desktop`（单实例、全局快捷键、托盘）、`cpui-test`、`cpui-icons`、`cpui-notify`；第三方 `cpui-icon`、`cpui-motion`、`cpui-router`、`cpui-ghostty`（终端）、`segal-cpui`（设计系统） | `gpui-component` 1.1（75+ 组件：Dock 面板、编辑器、虚拟列表、数据表、Markdown TextView、主题）、`gpui-kit`、`gpui 生态展示站`；数量与成熟度更高 | GPUI 的 Dock/面板/编辑器组件能省大量 M2 工作；CPUI 周边较新，但 `cpui-desktop` 的单实例/托盘正是桌面上要自己写的部分 |
| **架构契合度** | 即时模式 + "应用数据归你、界面状态归框架" 与我们的 `Workspace`/`EditorBuffer` 作为唯一真相的架构天然契合；每帧重建，需把解析/布局/渲染挡在 `ui()` 之外（用缓存 + 后台线程 + `Waker::wake`） | 保留模式，状态放 `Entity<AppState>`；异步用 GPUI executor（`cx.background_executor()`）；同样需要把后台渲染与 UI 分离 | 我们的 `hatsune-core` / `hatsune-markdown` / `hatsune-render` 不依赖 UI，两种后端都能接 |
| **许可/合规** | Apache-2.0；依赖 HarfRust、Skrifa、zeno、winit、softbuffer、AccessKit | Apache-2.0；注意 Zed 自家上层组件是 GPL，我们的组件选型已避开 | 持平 |
| **项目风险** | 极年轻（不足 1 个月），API 变动频繁，长期维护未知，0.x 无稳定承诺；单一维护方 | 0.x API 也在演进（已有 0.2→0.3 破坏性变化），由 Zed 公司维护，路线与编辑器强绑定 | GPUI 风险更可控 |

## 4. 关于性能数字的解读

CPUI 官方基准（`cpui.io/guides/performance/`，2026-12-11，Apple M4 Pro，macOS 27，release，scale 2）自述的注意事项，读表时必须带上：

1. 对比程序是"中文文本 + 计数器按钮 + 文本输入"的小程序，每帧只改一段文本——**偏向 CPUI 的"只重绘变化区"策略**；全帧成本是离屏测量的，不含呈现（presentation）。
2. "CPU per frame"只统计应用进程，不含 GPU 与窗口服务器的工作，因此 GPU 渲染器的成本被低估了一部分。
3. 对比中的 GPUI 是 0.2.2（"0.3.0 当时需要 nightly Rust"），不是当前的 0.3.0。
4. 全部数据来自一台机器，对比程序未入库，**无法从仓库复现**。
5. CPUI 每帧要重建所有声明的控件，官方也提醒"慢活不要放进 `ui()`"；而我们的编辑区恰恰是每帧都在变的重内容区（光标闪烁、选区、滚动、公式图替换）。

因此：CPUI 在"小而静"的界面上优势确凿；在"整窗滚动长文档 + 位图 + 连续输入"的 Hatsune 主场景下，双方都需要实测，不能直接搬用官方数字下结论。

## 5. 各自更适合什么

| 场景 | 更合适 |
|---|---|
| 设置面板、工具弹窗、列表/表格管理、小查看器、无 GPU/低内存环境、需要无 GPU 确定性截图 | **CPUI** |
| 长文编辑、富文本块渲染、大窗口高刷新率、已有组件化的面板/标签/编辑器需求、未来 Web 版 | **GPUI** |
| Hatsune（类 Typora 编辑器，键入密集 + 富内容 + 三端 + 截图验证） | **GPUI 主选**；CPUI 作 M0 对照与备选外壳 |

## 6. 决定规则与 M0 对照验证（Spike）

M0 中增加一项 1–2 天的并行验证，同一场景、同一机器、同一字体：

**统一场景**：1280×800 @2x，中文正文 + 1 张公式位图（resvg 输出）+ 1000 块虚拟列表；操作脚本：启动 → 首帧 → 连续输入 200 次 → 滚动到底 → 截图。

| 指标 | GPUI 原型（A） | CPUI 原型（B） |
|---|---|---|
| 无头/截图可行性（WSL2，无 Vulkan 时） | 需先装 lavapipe；失败则需 Xvfb/GL 或 Windows 侧 | 无需 GPU，`cpui-test` 直接出 PNG |
| 启动到首帧、内存占用 | 测 | 测 |
| 输入与滚动时的帧耗时 p95（整窗重绘） | 测 | 测 |
| 中文排版、IME 组合输入 | 测 | 测 |
| 自研块级编辑所需的底层文本 API 是否够用（光标命中、选区、样式 run） | 文档化 API 多 | 需评估 `Canvas`/`Custom` 能力与工作量 |
| 构建耗时与依赖（是否需 nightly/额外系统包） | 测 | 测 |

**切换到 CPUI 的触发条件（满足任意两条再讨论）**：

1. WSL2 开发机上 GPUI 的 GPU 渲染/无头截图无法稳定工作，且 Windows 侧测试不可行；
2. GPUI 自研 WYSIWYG 的文本原语遇到阻塞性问题，需要重写文本层；
3. 项目目标转向"极轻量、无 GPU、低内存优先"，且可放弃 Web 端规划；
4. CPUI 发布 1.0 或稳定承诺、补齐编辑器级文本 API，并有第三方编辑器类应用验证。

**不切换的理由若成立**：GPUI 原型在 WSL2 跑通（lavapipe 可接受）、帧耗时达标、gpui-component 的 Dock/编辑器组件可用——则维持 GPUI，CPUI 记录为备选外壳（因为 `hatsune-ui` 之外的 crate 都不依赖 UI，未来替换成本被隔离在一个 crate 内）。
