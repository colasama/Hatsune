# 03 · 目录结构

## 1. 仓库结构

```
Hatsune/
├── Cargo.toml                      # workspace 根：成员、共享依赖版本、profile
├── Cargo.lock                      # 提交（二进制项目）
├── rust-toolchain.toml             # 固定 channel = stable + 最低版本（M0 用 rustup update 后写入）
├── rustfmt.toml
├── clippy.toml
├── .gitignore
├── README.md
├── docs/                           # 设计与方案（本目录）
│   ├── README.md
│   ├── 01-overview.md
│   ├── 02-architecture.md
│   ├── 03-directory-structure.md
│   ├── 04-workspace-format.md
│   ├── 05-markdown-compat.md
│   ├── 06-testing.md
│   └── 07-roadmap.md
├── crates/
│   ├── hatsune-core/               # 领域核心：无 UI、无 markdown 解析依赖
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── error.rs            # CoreError
│   │   │   ├── workspace.rs        # Workspace 生命周期、内部文件判定、新建/重命名/移动/删除
│   │   │   ├── fs_tree.rs          # 目录扫描、排序、忽略规则、增量刷新
│   │   │   ├── meta.rs             # workspace.json 读写、版本迁移、未知字段保留
│   │   │   ├── tags.rs             # 标签定义、文件关联、筛选（AND/OR、未标记）
│   │   │   ├── session.rs          # session.json 读取、恢复容错、保存防抖
│   │   │   ├── autosave.rs         # SaveCoordinator、原子写、冲突检测、恢复 journal
│   │   │   ├── watcher.rs          # notify 封装、事件去抖与归一化
│   │   │   ├── external.rs         # 外部文件、转换为内部文件
│   │   │   ├── paths.rs            # 路径规范化、相对路径、文档 key
│   │   │   └── lock.rs             # 单实例锁
│   │   └── tests/                  # 工作区/标签/会话/自动保存/外部文件集成测试
│   │       ├── workspace_flow.rs
│   │       ├── autosave_and_recovery.rs
│   │       ├── session_restore.rs
│   │       ├── tags_filter.rs
│   │       └── external_convert.rs
│   ├── hatsune-markdown/           # Markdown → AST + 源区间（纯函数）
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── options.rs          # comrak 扩展开关（对齐 Typora）
│   │   │   ├── parse.rs            # 入口：parse(&str) -> ParsedDocument
│   │   │   ├── ast.rs              # Block / InlineSpan / Heading / ParsedDocument
│   │   │   ├── preprocess.rs       # Typora 扩展预处理（[TOC]、flow/sequence 识别、emoji 短码）
│   │   │   ├── toc.rs              # [TOC] 生成、标题 slug
│   │   │   ├── emoji.rs            # 短码表（构建时生成）
│   │   │   └── spans.rs            # sourcepos → 字节区间、行、块边界
│   │   └── tests/
│   │       ├── commonmark.rs       # CommonMark/GFM 基础
│   │       ├── typora_ext.rs       # Typora 扩展逐项
│   │       ├── fixtures.rs         # 扫描 fixtures/docs/*.md 做 AST 快照
│   │       └── snapshots/          # insta 快照
│   ├── hatsune-render/             # 渲染数据层：布局、主题、图像化
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── layout.rs           # 块 → 行内 span 的基础排版数据
│   │   │   ├── theme.rs            # 主题 token 解析
│   │   │   ├── math.rs             # katex-rs/katex-native → SVG/位图；基线深度；错误结果
│   │   │   ├── diagram.rs          # merman → SVG/位图；flow/sequence 转译；错误结果
│   │   │   ├── code.rs             # tree-sitter 高亮 → 样式区间
│   │   │   ├── image.rs            # 本地/网络图片解析与解码
│   │   │   ├── svg.rs              # resvg 栅格化（数学/图表/内联 SVG 共用）
│   │   │   ├── cache.rs            # 内容哈希 key、内存 LRU、磁盘缓存（.hatsune/cache/render）
│   │   │   └── service.rs          # 渲染队列、去重、优先级、取消
│   │   └── tests/
│   │       ├── math_cases.rs
│   │       ├── diagram_cases.rs
│   │       └── snapshots/          # 渲染产物（PNG）快照
│   ├── hatsune-ui/                 # GPUI 视图与状态（唯一依赖 gpui 的功能 crate）
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── app.rs              # AppState、初始化、事件分发
│   │   │   ├── actions.rs          # 动作与快捷键
│   │   │   ├── state/              # 不依赖图形后端
│   │   │   │   ├── tabs.rs
│   │   │   │   ├── editor_state.rs # 文档、光标、撤销、保存
│   │   │   │   ├── commands.rs     # 编辑命令：列表续行、配对、格式、表格、移动行
│   │   │   │   ├── lines.rs        # 行前缀、单词与字素边界
│   │   │   │   ├── search.rs       # 查找替换
│   │   │   │   └── display.rs      # 源码 → 显示行（隐藏语法、偏移映射）
│   │   │   ├── views/
│   │   │   │   ├── window.rs       # 主窗口、提示条、输入分发
│   │   │   │   ├── bindings.rs     # 快捷键与应用菜单
│   │   │   │   ├── tab_bar.rs      # 与标题栏合并的标签
│   │   │   │   ├── sidebar.rs      # 文件树、标签筛选、大纲
│   │   │   │   ├── picker.rs       # 命令面板、快速打开、全文搜索、标签
│   │   │   │   ├── find_bar.rs     # 查找替换条
│   │   │   │   ├── menu.rs         # 右键菜单
│   │   │   │   ├── input.rs        # 单行输入框
│   │   │   │   ├── media.rs        # 公式、图表、图片的异步加载
│   │   │   │   ├── motion.rs       # 缓动与弹性动画
│   │   │   │   ├── icons.rs / palette.rs / welcome.rs
│   │   │   │   └── editor/         # 布局、绘制、滚动与光标动画
│   │   │   ├── theme.rs
│   │   │   └── lib.rs
│   │   └── tests/
│   │       ├── state_tests.rs
│   │       ├── command_tests.rs    # 编辑命令
│   │       └── display_tests.rs    # 显示行与偏移映射
│   ├── hatsune-app/                # 二进制入口
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs             # 参数解析、日志、启动
│   │       ├── cli.rs              # --screenshot / --workspace / --file / --theme / --size / --mode
│   │       ├── platform.rs         # 日志、解析系统交来的文件 URL
│   │       └── screenshot.rs       # 截图模式驱动（窗口就绪 → 截图 → 退出）
│   └── hatsune-testkit/            # 测试工具库
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs
│           ├── fixture.rs          # 定位 fixtures/、构造临时工作区
│           ├── visual.rs           # 无头渲染 → PNG、像素 diff、基线管理
│           └── harness.rs          # 等待 READY、启动/关闭应用（真实窗口模式）
├── assets/
│   ├── fonts/                      # 内嵌界面/等宽字体（含许可文件）
│   ├── icons/                      # SVG 图标
│   └── themes/{light,dark}.json
├── fixtures/
│   ├── docs/                       # 测试用 Markdown 文档（见 05 §6、06 §2）
│   │   ├── 01-typora-showcase.md
│   │   ├── 02-math.md
│   │   ├── 03-diagrams.md
│   │   ├── 04-code.md
│   │   ├── 05-large.md
│   │   ├── 06-edge.md
│   │   └── expectations/*.json     # 每篇文档的元素计数/无错误断言
│   ├── images/                     # 测试图片（png/svg/webp）
│   └── workspace-sample/           # 带 .hatsune 的示例工作区（无外部文件路径）
├── tests/                          # 顶层端到端测试
│   ├── e2e_flow.rs                 # 选文件夹 → 新建 → 编辑 → 自动保存 → 重启恢复
│   ├── e2e_external.rs             # 打开外部 → 保存 → 转换为内部
│   └── snapshots/                  # 截图基线 <scene>@{theme}@{scale}.png + 说明
├── scripts/
│   ├── setup-linux-deps.sh         # 安装构建/运行依赖（含 Vulkan ICD、字体）
│   ├── screenshot.sh               # Xvfb 下启动应用并截图（真实窗口后备方案）
│   └── check-visual.sh             # 生成并对比全部截图
└── .github/workflows/ci.yml        # Linux 测试+截图；macOS/Windows 构建（后补）
```

## 2. Crate 依赖图

```
hatsune-app ─┬─ hatsune-ui ─┬─ hatsune-render ─┬─ hatsune-markdown
             │              │                   └─ hatsune-core (仅类型/路径，不用于 IO)
             │              └─ hatsune-core
             └─ hatsune-testkit (dev)
hatsune-ui (dev) ─┬─ hatsune-testkit
                  └─ hatsune-app 的 screenshot 模块（可选：避免循环则把截图驱动放 testkit）
```

约束：`hatsune-core`、`hatsune-markdown`、`hatsune-render` 不依赖 `gpui`（`hatsune-render` 输出自己的 `Bitmap`/布局结构，由 UI 转成 GPUI 类型）。这条边界保证核心可独立测试，也保留备选方案 B 的换壳能力。

## 3. 运行时：工作区目录

用户选择的工作区（保存文件夹）：

```
<workspace>/
├── .hatsune/                       # 元数据目录（位于工作区根目录）
│   ├── workspace.json              # 工作区元数据：标签定义、每文件 tags/pinned 等（可进 git）
│   ├── session.json                # 最后打开状态（机器本地，建议 gitignore）
│   ├── lock                        # 单实例锁（pid + 启动时间）
│   ├── recovery/                   # 崩溃恢复 journal（建议 gitignore）
│   ├── cache/                      # 渲染缓存，可随时删除（建议 gitignore）
│   │   ├── render/<hash>.png
│   │   └── thumbs/<hash>.png
│   └── assets/<doc-key>/           # 可选：附件集中模式
├── notes/                          # 用户的目录树，原样保留
│   ├── meeting.md
│   └── meeting.assets/             # 默认附件模式：与文档同级的 <文档名>.assets/（Typora 习惯）
│       └── image-1.png
├── Index.md
└── ...                             # 其余 .md 与资源
```

- 笔记文件永远是普通 `.md`；删除 `.hatsune/` 只会丢标签/会话/缓存，不丢内容。
- 工作区 `.gitignore` 建议（文档给出模板，不自动强加）：
  ```
  .hatsune/session.json
  .hatsune/cache/
  .hatsune/recovery/
  .hatsune/lock
  ```

## 4. 全局（应用级）配置

```
~/.config/hatsune/config.toml     # last_workspace、主题、快捷键覆盖、默认附件模式
~/.local/state/hatsune/logs/      # 日志
~/.cache/hatsune/                 # 全局字体/图片缓存（与工作区无关的部分）
```

Windows/macOS 使用平台标准目录（`directories` crate 解析）。

## 5. 命名与代码约定

- crate 名前缀 `hatsune-`；模块用英文小写蛇形；领域类型 `Workspace`、`DocumentSnapshot`、`Block`、`Tag`、`Session`、`EditorBuffer`。
- 公开 API 必须有文档注释；`#![deny(unsafe_code)]`（除平台集成处显式 `allow`）。
- 提交信息 Conventional Commits（`feat:`, `fix:`, `docs:`, `test:`）。
- `cargo fmt` + `cargo clippy -- -D warnings` 作为 M0 起每个里程碑的准入门槛。
