# 02 · 架构设计

## 1. 分层

```
┌─────────────────────────────────────────────────────────────┐
│ hatsune-app        可执行入口、平台集成、--screenshot CLI     │
├─────────────────────────────────────────────────────────────┤
│ hatsune-ui         GPUI 视图、应用状态、动作/快捷键、主题      │
│   ├─ 依赖 hatsune-render（布局与图像）                        │
│   ├─ 依赖 hatsune-markdown（解析）                            │
│   └─ 依赖 hatsune-core（工作区/文件/标签/会话/自动保存）        │
├─────────────────────────────────────────────────────────────┤
│ hatsune-render     块布局计算、主题 token、数学/图表/代码渲染   │
│ hatsune-markdown   comrak + Typora 扩展 → AST + 源区间        │
│ hatsune-core       Workspace、文件树、标签、元数据、会话、       │
│                    自动保存、恢复 journal、watcher、外部文件     │
└─────────────────────────────────────────────────────────────┘
hatsune-testkit      测试夹具、无头渲染 harness、基线对比
```

依赖规则（由 `cargo deny`/代码评审保证）：

- `hatsune-core` 不依赖任何 UI 或 markdown 解析细节，只认识路径、字节和元数据。
- `hatsune-markdown` 不触碰文件系统，输入 `&str`，输出带源区间的 AST。
- `hatsune-render` 只吃 `DocumentSnapshot` + 资源解析回调（找图片、找公式），不知道"工作区"的存在。
- `hatsune-ui` 是唯一编排者；所有状态变更通过 `Workspace` 的领域 API 完成。
- 所有 crate（除 ui/app）都能在无显示器环境下单元测试；`hatsune-ui` 的核心逻辑用 `#[gpui::test]` + `TestAppContext` 测试，渲染结果用无头渲染测试。

## 2. 核心数据流

**启动**

```
全局配置 ~/.config/hatsune/config.toml (last_workspace)
  → Workspace::open(root)          读取 .hatsune/workspace.json，获取单实例锁
  → 后台扫描目录树（忽略 .hatsune、隐藏文件、不跟随符号链接）
  → 读取 .hatsune/session.json → 恢复窗口几何、标签页、激活项、光标/滚动、侧栏、标签筛选
  → 恢复前检查 recovery/ 中是否有比正式文件更新的 journal → 有则提示恢复
  → 渲染窗口
无 last_workspace 或路径失效 → 欢迎页：选择文件夹 / 打开外部文件
```

**编辑 → 保存**

```
键盘/IME 事件 → EditorBuffer(ropey) 应用事务 → 文档标脏（revision+1）
   ├─ 250ms 无输入 → 原子写回 .md → 清脏 → 更新 workspace.json 的 updated_at
   ├─ 失焦 / 切换标签 / 关闭窗口 → 立即 flush（跳过防抖）
   └─ 等待期间 >500ms 且有脏 → 写 .hatsune/recovery/<doc-key>.md（崩溃恢复）
解析（按块增量）→ 布局 → GPUI 绘制；数学/图表进后台渲染队列 → 位图缓存 → 完成后重绘
```

**外部变更**

```
notify watcher（后台线程）→ 事件去抖 150ms → 主线程
   ├─ 非脏文件：内容变化 → 重新加载并刷新视图
   ├─ 脏文件：比较磁盘 mtime/哈希与基线 → 冲突横幅：保留我的 / 加载磁盘 / 另存
   └─ 目录变化：增量刷新文件树（保持展开状态与选中项）
```

## 3. 模块职责

### 3.1 工作区（`hatsune-core::workspace`）

- `Workspace::create(root)`：建 `.hatsune/`、`workspace.json`（`version: 1`）、获取 `.hatsune/lock`。
- `Workspace::open(root)`：校验并迁移版本；识别"内部文件" = canonicalize 后位于 root 下的路径。
- 新建文件：命名去重（`Untitled.md`, `Untitled 1.md`…），默认落在侧栏当前选中目录，否则工作区根。
- 重命名 / 移动 / 删除：同步更新 `workspace.json` 的文件元数据 key、会话中引用的路径；重命名时 UI 提示是否更新其他文档里的相对链接（M5 起）。
- 提供 `WorkspaceEvent`（文件树变化、元数据变化、外部文件列表变化）供 UI 订阅。

### 3.2 文件树（`hatsune-core::fs_tree`）

- 数据：`TreeNode { name, rel_path, kind: Dir | File, children }`，只包含工作区内的条目。
- 排序：目录在前，名称自然排序（数字按数值比较）；保持会话里记录的展开集合。
- 忽略：`.hatsune`、以 `.` 开头的条目、`workspace.json` 之外的非 `.md`/资源文件在树中默认以弱化样式显示（可打开，但不算笔记）。
- 符号链接不跟随（防环）；大小写敏感由文件系统决定，比较路径时做规范化。

### 3.3 标签（`hatsune-core::tags`）

- 标签定义：`Tag { id, name, color? }`，存于 `workspace.json`。
- 文件关联：`files[rel_path].tags: Vec<TagId>`。
- 筛选：侧栏顶部标签条 → 多选；模式 `all`（AND，默认）/ `any`（OR）+ 可勾选"未标记"。结果是与文件树同构的**虚拟视图**（只显示命中的文件，保留其所在目录层级），磁盘上没有任何移动。
- 打标入口：右键菜单、命令面板、标签栏拖拽；只写 `workspace.json`，不触碰 `.md`。
- front matter 中已有的 `tags` 仅作展示/一次性导入（M4+），绝不自动回写。

### 3.4 元数据（`hatsune-core::meta`）

- 见 [04-workspace-format.md](04-workspace-format.md)。
- 写入一律"临时文件 + fsync + rename"；读取时保留未知字段（向后兼容）；`version` 驱动迁移。
- 单实例锁：`.hatsune/lock` 写入 pid + 启动时间；发现陈旧锁（进程不存在）自动接管。

### 3.5 实时保存（`hatsune-core::autosave`）

- 每个打开的文档一个 `SaveCoordinator`：持有 `dirty_revision`、`saved_revision`、防抖定时器。
- 写盘策略：写同目录临时文件 → `fsync` → `rename` 覆盖（同文件系统原子）；保留原文件权限位。
- 写前冲突检测：若磁盘文件的 mtime/size 与上次读取基线不同且内容哈希不同 → 不覆盖，回报 `SaveOutcome::Conflict`。
- 失败（只读、磁盘满、权限）：保留脏状态，恢复 journal 持续落盘，状态栏以单一小圆点 + 红点表达，不弹模态框。
- 外部文件同样适用；外部文件不写工作区 meta，也不生成 `workspace.json` 条目（外部标签不参与筛选，符合"内部文件系统"边界；打开记录写入 session 的 `external` 列表）。
- 撤销/重做：`EditorBuffer` 基于 ropey 的事务栈，保存不影响撤销栈。

### 3.6 会话恢复（`hatsune-core::session`）

"记录最后打开时候的样子"涵盖：

| 维度 | 字段 |
|---|---|
| 窗口 | 宽、高、位置、是否最大化 |
| 标签页 | 每个标签的来源（内部/外部）、路径、光标（anchor/head 字节偏移）、滚动位置（首个可见块 + 块内偏移）、编辑模式（wysiwyg / source）、预览是否打开 |
| 激活项 | 当前激活标签、侧栏当前高亮文件 |
| 侧栏 | 显示/隐藏、宽度、各目录展开状态、标签筛选（选中的标签、模式）、是否展开"外部"分组、排序方式 |
| 编辑器 | 内容栏最大宽度（行宽）、字体缩放、主题（浅/深/跟随系统） |
| 外部文件 | 最近打开的外部文件路径列表（重启后仅自动恢复仍在磁盘上的） |

- 保存时机：任何上述状态变化后 1s 防抖写盘；窗口关闭/退出时强制写盘；每 10s 周期兜底（应对强杀）。
- 写盘失败不影响编辑；下次再试。
- 恢复容错：session 中引用的内部文件已不存在 → 跳过该标签；外部文件不存在 → 跳过并提示一次（不弹窗风暴）。

### 3.7 外部文件（`hatsune-core::external`）

- `DocumentOrigin::Internal(RelPath) | External(AbsPath)`；标签栏与编辑器给外部文件显示小箭头标志（图标 + 弱化文件名颜色，不加文字标签）。
- 打开方式：欢迎页"打开文件"、Ctrl+O、系统文件关联/命令行参数；外部文件列入侧栏底部"外部"分组（仅会话内），可关闭移除。
- **转换为内部文件**：选择目标目录（默认上次目标，首次为工作区根）→ 复制/移动（同文件系统 rename，否则 copy 后删除源）→ 同名冲突自动加后缀 → 迁移：session 标签改为 Internal、`workspace.json` 保留该文档的 tags（若有）、更新标签栏与文件树 → 若允许，重写文档内的相对图片路径（M5 起，可取消）。原路径不保留副本（移动语义）；命令面板同时提供"另存为内部副本"（复制语义）。
- 外部文件只读场景（权限不足）时进入只读模式：压缩机图标 → 锁定小图标，编辑被阻止并提示。

### 3.8 编辑器与 WYSIWYG（`hatsune-ui::editor`）

**文档模型**

```rust
struct DocumentSnapshot {
    version: u64,
    source: Rope,                       // 唯一致命真相（磁盘 .md 的内存镜像）
    blocks: Vec<Block>,                 // 顶层块，带源字节区间
    outline: Vec<Heading>,              // 大纲
}
struct Block { kind: BlockKind, span: Range<usize>, line_range: Range<usize>, content_hash: u64 }
enum BlockKind {
    Paragraph, Heading(1..=6), CodeBlock{lang}, MathBlock, Diagram{kind},
    List{ordered, items}, Quote, Table{aligns}, ThematicBreak, HtmlBlock,
    FrontMatter, Toc, FootnoteDef,
}
```

- 解析：`hatsune-markdown` 输出带 `sourcepos` 的 AST，转成上面的 `Block` 列表。编辑后只重解析受影响的块范围（首尾各扩一个空行边界），大文档整篇解析 >8ms 时自动退化为增量。
- 行内结构（强调、链接、行内代码、行内公式、行内图片、脚注引用、高亮、上下标、emoji）以 `InlineSpan { range, style: InlineStyle, payload }` 挂到块上。

**渲染（非激活块）**

- 每个块按主题排版成 `gpui::StyledText` 或自定义 `Element`（列表缩进/表格/引用竖线/代码块圆角背景）。
- 行内公式、行内图、公式块、图块 → `hatsune-render` 后台渲染为 `Arc<Image>`，布局时预留占位（上限尺寸 + 基线深度），完成后替换。
- 图片：本地相对路径（相对当前文档目录）异步加载，进入视口才解码；先显示尺寸占位。
- 虚拟滚动：记录每个块的估算/实测高度，只构建与布局视口 ± 2 屏的块。

**编辑（激活块）**

- 光标进入块 → 该块切换为"源码态"（等宽叠加在正文排版上，行内语法符号显现），与 Typora 行为一致；离开后回到渲染态。
- 块内编辑用 `StyledText` 光标命中（`index_for_point` / `point_for_index`）；跨块选择在 M4 后支持，M2–M3 源码模式承担全部编辑。
- 表格块：渲染为网格，激活单元格为源码输入，标签/方向键导航；行/列增删走命令（M5）。
- 列表块：Enter 自动续列表项、Backspace 取消缩进/退出列表（M3 源码模式先行）。
- IME：监听 GPUI 平台输入法事件；中文/日文组合输入在 Linux 与 Windows 上作为 M4 的必测项（见 07 风险表）。
- 撤销/重做：事务以"块编辑批次"为单位合并（同一块 500ms 内的连续输入合并为一步）。

**源码模式**（Ctrl+/）

整篇源码 + tree-sitter 语法高亮（可复用 gpui-component 的 `EditorState`，或自建只读/可编辑文本层）。

## 4. 界面布局（克制原则）

```
┌──────────┬──────────────────────────────────────┐
│ 文件树    │ 标签栏：meeting.md   draft.md ↗   × │
│ ▸ notes  ├──────────────────────────────────────┤
│   a.md ● │                                      │
│   b.md   │           内容区（居中限宽）            │
│ 外部      │                                      │
│  draft ↗ │                                      │
│          ├──────────────────────────────────────┤
│          │ 状态栏：仅一个保存圆点 · 字数(可选)      │
└──────────┴──────────────────────────────────────┘
```

- 无菜单栏堆字：常用动作在右键菜单、顶部图标区（极简）与命令面板（Ctrl+Shift+P）。
- 标签/外部标志用图标与颜色，不写"外部""已保存"等文字；悬停才给 tooltip。
- 侧栏顶部：标签筛选条（圆点 + 名称，选中即筛选）；拖动侧栏边缘调宽。
- 欢迎页：只有一个动作区——"选择文件夹"与"打开文件"。

## 5. 线程与任务模型

- UI 主线程：GPUI 事件循环；所有视图状态在 `Entity<AppState>` 内。
- 后台执行器（`cx.background_executor()`）：目录扫描、文件读写、哈希、watcher 事件转换。
- 渲染队列（`hatsune-render::RenderService`）：按优先级（视口内 > 预取）执行数学/图表/SVG 渲染；同 key 请求去重；结果进内存 LRU + 磁盘缓存；离开视口的任务可取消。
- 通道：watcher 线程 → `async_channel` → 主线程 `cx.notify()`。

## 6. 错误处理与可观测性

- `hatsune-core` 使用 `thiserror` 定义 `CoreError`（IO、锁、格式版本、冲突、只读等）；UI 层把错误映射为状态栏圆点颜色 + 可展开的提示条。
- 日志：`tracing` 分级输出到 `~/.local/state/hatsune/logs/`；`--screenshot` 模式输出机器可读的 `READY`/`ERROR` 行供脚本等待。

## 7. 主题与资源

- 主题 token 文件 `assets/themes/{light,dark}.json`：颜色、字号、行高、间距、代码块圆角；渲染层与 UI 共用同一套 token，保证数学/图表图片也用同一前景色渲染（缓存 key 含主题色）。
- 字体：界面拉丁字体内嵌；正文默认系统字体（Linux 中文当前环境有 WenQuanYi Zen Hei，可建议安装 Noto CJK）；代码块内嵌等宽字体（如 JetBrains Mono / Lilex，注意许可）。
- 图标：Lucide 风格线性图标，SVG 内嵌。
