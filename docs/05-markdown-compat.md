# 05 · Markdown 渲染与 Typora 语法兼容

## 1. 管线

```
.md 源文本（Rope 切片，原样不改写）
   │  ① 预处理（不改源，只产出附加信息；偏移全部映射回源字节区间）
   │     - CRLF 归一化副本 + 偏移表；BOM 剥离
   │     - [TOC] 段落识别；flow/sequence 代码围栏标记；front matter 切分（comrak 负责）
   ▼
comrak（CommonMark 100% + GFM + 扩展，带 sourcepos）
   │  ② AST → hatsune 中间表示
   ▼
ParsedDocument { blocks: Vec<Block>, outline: Vec<Heading> }
   │  Block = { kind, span: Range<usize>, line_range }；行内 = Vec<InlineSpan>
   │  ③ 后处理：emoji 短码（仅 Text 节点）、脚注收集、标题 slug、TOC 生成
   ▼
hatsune-render：块 → 排版数据（行内样式 run、缩进、表格网格、占位尺寸）
   │  ④ 异步图像化：数学（katex-rs → katex-native → SVG → resvg）、图表（merman → SVG → resvg）、
   │     内联 SVG、图片解码 → 按内容哈希缓存
   ▼
hatsune-ui（GPUI）：StyledText / 自定义 Element / 图像元素 → GPU
```

关键约束：**源文本是唯一真相**。解析器永远不输出"改写过"的文本；所有渲染都是 `span → 样式` 的映射，编辑直接作用在源文本上，因此保存回去的 `.md` 与用户输入逐字节一致（仅做用户明确触发的格式化）。

## 2. comrak 选项（`hatsune-markdown::options`）

```rust
ExtensionOptions {
    strikethrough: true, table: true, autolink: true, tasklist: true,
    footnotes: true, superscript: true, subscript: true, highlight: true,
    math_dollars: true, math_dollars_block: true,
    front_matter_delimiter: Some("---".into()),
    header_ids: None,            // 标题 slug 由我们生成（与 Typora/TOC 行为对齐）
    ..Default::default()
}
ParseOptions { default_info_string: None, ..Default::default() }
RenderOptions { sourcepos: true, .. }   // 仅用于中间步骤；渲染不经过 HTML
```

- 关闭 `unsafe_`、`tagfilter` 等不相关项；`alerts`、`wikilinks` 等非 Typora 语法默认关闭（可作为设置项）。
- `cjk-friendly-emphasis` 打开：中文与强调符相邻（如 `**"引号"**文本`）的边界情况与 Typora 行为一致，纳入兼容测试。
- sourcepos 的列号按 UTF-8 字节或字符（`sourcepos_chars`）由 comrak 配置决定；我们用行索引把 (行, 列) 统一换算为源字节偏移，并在测试中对中文/emoji 行做校验。

## 3. Typora 语法兼容矩阵

级别说明：**完整** = 语义与展示与 Typora 一致；**转译** = 语法被接受的旧格式转成等价结构后渲染；**降级** = 保证不丢内容，以可读的源码/提示形式呈现。

### 3.1 基础语法（CommonMark + GFM）

| 语法 | 级别 | 说明 |
|---|---|---|
| 标题 ATX `#` – `######`、Setext `===` / `---` | 完整 | 大纲面板与 `[TOC]` 取标题 |
| 段落、硬换行（行尾两空格 / `\`）、软换行 | 完整 | 中文排版下软换行不插空格 |
| 强调：`*斜体*`、`_斜体_`、`**粗体**`、`__粗体__`、`***粗斜体***` | 完整 | GPUI `TextRun` 字体/字重/斜体 |
| 删除线 `~~text~~` | 完整 | 实际渲染由渲染层绘制删除线（不依赖 `TextRun.strikethrough` 的细节） |
| 高亮 `==text==` | 完整 | comrak `highlight` 扩展；主题高亮背景色 |
| 上下标 `H~2~O`、`X^2^` | 完整 | comrak `subscript`/`superscript`；渲染为缩小字号 + 基线偏移的自绘 run |
| 引用 `>`（嵌套、内含列表/代码/公式） | 完整 | 左侧竖线 + 缩进 |
| 无序/有序列表（嵌套、起始编号、松散/紧凑） | 完整 | 圆点 • ◦ ▪ / 数字；任务列表 `- [ ]` `- [x]` 为可点击复选框（M4） |
| 行内代码、围栏代码块（``` / ~~~，info string）、缩进代码块 | 完整 | 代码高亮见 §4.3 |
| 链接：行内、引用式、自动链接 `<url>`、邮件 | 完整 | `Ctrl/Cmd+点击` 打开；内部 `.md` 相对链接在应用内打开 |
| 图片 `![alt](path "title")` | 完整 | 相对当前文档目录解析；支持 png/jpg/gif(首帧)/webp/svg/bmp；HTML `<img width>` 尺寸生效 |
| 分隔线 `---` / `***` / `___` | 完整 | — |
| 表格（GFM，列对齐 `:--` `--:` `:-:`） | 完整 | 表头样式、隔行底纹、对齐 |
| HTML 块与行内 HTML | 降级（白名单） | 渲染安全子集：`br` `sub` `sup` `kbd` `mark` `u` `img` `a` `details/summary` `div align`；其余原样以弱化源码显示；不执行脚本 |
| 转义 `\*`、实体 `&amp;` `&#x1F600;` | 完整 | — |
| 代码内不解析任何标记 | 完整 | 围栏优先级与 CommonMark 一致 |

### 3.2 Typora 扩展

| 语法 | 级别 | 实现 |
|---|---|---|
| YAML front matter（文档开头 `---` 块） | 完整 | comrak `front_matter_delimiter`；渲染为浅色折叠卡片（键值只读视图，点击切源码）；不写回 |
| 脚注 `[^id]` 与定义 `[^id]: text` | 完整 | comrak `footnotes`；文末脚注区自动编号；重复引用回跳 |
| 目录 `[TOC]` | 完整 | 独立段落上的 `[TOC]` 生成目录块（标题层级缩进 + 锚点跳转）；编辑时显示源码 |
| 数学：行内 `$...$` | 完整 | KaTeX 语法；`$` 紧贴内容（不跟随空格）时识别，与 Typora 规则一致；`\$` 转义 |
| 数学：块级 `$$...$$`（单行或多行） | 完整 | 居中式显示；支持 `\tag`、`\begin{aligned}` 等环境；超出内容宽度时整体等比缩小 |
| 代码块语法高亮 | 完整 | tree-sitter；未知语言退化为纯文本 |
| 任务列表 | 完整 | `- [ ]` / `- [x]` / `- [X]` |
| Emoji 短码 `:smile:` | 完整 | 仅正文文本节点替换（代码/链接 URL/公式内不替换）；用系统 emoji 字体绘制 |
| Mermaid 图（```mermaid） | 完整（子集与偏差见 §4.2） | merman 渲染；支持 flowchart、sequence、class、state、ER、gantt、pie、journey、gitGraph、mindmap、timeline、quadrant、xychart、requirement、C4、sankey、block、packet、architecture 等 35 类族 |
| 旧式流程图（```flow，flowchart.js 语法） | 转译 | `st=>start:` `e=>end:` `op=>operation:` `cond=>condition:` `io=>inputoutput:` `sub=>subroutine:`、`a->b->c`、`->|label|` 转换为 Mermaid flowchart；无法转换时降级为源码 + 提示 |
| 旧式时序图（```sequence，js-sequence-diagrams 语法） | 转译 | `A->B: msg`、`A-->B: msg`、`Note left of/right of/over`、`participant` 转换为 Mermaid sequenceDiagram |
| 图片相对路径、粘贴图片自动落盘 | 完整 | 粘贴/拖入 → `<文档名>.assets/image-N.png`（或 `.hatsune/assets/<doc-key>/`），插入相对路径 |
| 公式编号与引用 | 扩展 | katex-native 支持 `\tag`；`\label`/`\eqref` 跨块编号为 M5 可选 |
| 数学宏（`\def`/`\newcommand`、front matter `math` 自定义宏） | 扩展 | M5 可选；不支持时渲染为错误样式而不影响其余内容 |

### 3.3 明确不在范围内

- GitHub 专属的 alerts、wikilinks、`@` 提及；Typora 的"类型专注/打字机模式"属于编辑器交互，不是语法（M5 可加打字机滚动）。
- 脚本执行、任意 HTML 交互。

## 4. 渲染细节

### 4.1 数学

- 依赖：`katex-rs`（解析，产 KaTeX 风格 span 树）+ `katex-native`（套用 KaTeX CSS 与字体度量，产 em 坐标系显示列表：`Text / Rect / Path / Line`），经 `svg::to_svg` / `svg::to_svg_display` 输出 SVG，再由 `resvg` 栅格化为位图（按设备像素比，1×–3×）。
- 内嵌字体：KaTeX 的 20 个字体文件（~0.5 MB，SIL OFL 1.1），随二进制分发并附许可。
- 排版与对齐：行内公式按基线对齐（布局给出深度 depth，作为图像基线偏移）；块级公式水平居中，上下留白由主题决定。
- 缓存 key：`(math_renderer_version, latex, display, font_size_px, scale, foreground, background)`；磁盘缓存 `.hatsune/cache/render/`，内存 LRU 64 张位图。
- 错误呈现：解析失败 → 原样显示 `$...$` / `$$...$$` 源码，红色波浪下划线，悬停显示错误消息；不阻塞其余文档渲染。
- 已知偏差（记录在案，测试里标记为 `known_gap`）：`\mapsfrom`、`\reflectbox` 不支持；`\begin{CD}`（amscd）不支持；不自动断行（超宽采用整体缩放）；数学内 CJK 宽度为估算值。
- 兜底：特性开关 `math-backend = "katex-js"` 时改用 `katex`（QuickJS 内嵌真 KaTeX），仅用于排查偏差，默认不启用。

### 4.2 图表（Mermaid / flow / sequence）

- 依赖：`merman 0.13`（`Renderer::new().render_svg(source)`，保持 Mermaid 12.4.1 兼容语义，优先 parity SVG 输出）。纯 Rust、headless，无需浏览器或 JS 运行时。
- 主题：把应用的浅/深主题 token 传给 merman 的 theme 配置；SVG 中的文字字体优先用内嵌字体，缺失时回退系统字体（会影响度量，测试用固定字体保证确定性）。
- 尺寸：渲染为固有宽高；宽度超过内容栏时等比缩小到内容栏宽度（下限 50% 后允许横向滚动）；高度超过 70% 视口时同样等比缩小。居中显示。
- 交互（M5）：悬停显示放大镜图标，点击进入灯箱（全屏可缩放查看）；块处于编辑态时显示 Mermaid 源码。
- 错误呈现：语法错误 → 源码块保持原样 + 右上角小警告图标，下方一行错误摘要；不打断其余渲染。
- 缓存 key 同上：`(diagram_renderer_version, source, theme, scale)`。
- 备选实现：`mermaid-rs-renderer 0.3`（23 种图，自带 PNG 输出），在 merman 失败的图上可尝试；两者都失败才走错误呈现。

### 4.3 代码高亮

- tree-sitter 语法与查询随二进制打包（M3 第一批：rust、typescript、javascript、tsx、python、c、cpp、go、json、yaml、toml、bash、html、css、sql、java、csharp、markdown）。
- 高亮产出 `Vec<(Range<usize>, HighlightStyle)>`，直接喂给 `StyledText::with_highlights`；配色来自主题 token（与 gpui-component 的 `HighlightStyle` 兼容）。
- 代码块：等宽字体、圆角背景、可选行号（默认关）、超长行横向滚动；未标注语言纯文本；`text`/`plain` 同样。

### 4.4 图片与附件

- 解析顺序：相对文档目录 → 工作区根 → 绝对路径；URL 解码、`~` 展开不做（安全）。
- 粘贴/拖入图片：写入 `<文档名>.assets/`（重名自动 `image-1`、`image-2` 递增），在光标处插入 `![](相对路径)`。
- 网络图片 `http(s)`：M5 起可选开启（`reqwest` 后台下载 + 大小限制 20 MB + 磁盘缓存）；默认关闭，显示占位图标与 URL。
- 损坏图片：占位 + 替代文本。

### 4.5 标题锚点与内部跳转

- 标题 slug：与 Typora 对齐——小写、空白转 `-`、去除标点（保留中文）；重名追加 `-1`、`-2`。
- 页内链接 `[x](#slug)` 滚动到对应块；文档间相对链接 `[x](./other.md)` 在应用内以内部/外部文件打开。

## 5. WYSIWYG 行为对照（编辑器交互，非语法）

| Typora 行为 | 我们的实现阶段 |
|---|---|
| 激活块显示源码、其余块渲染 | M4（块级混合模式） |
| 输入 `# ` 自动变标题、`- ` 自动列表、`$$` 回车生成公式块 | M4（输入规则，可在源码态使用） |
| 表格可视化编辑与行列增删 | M4–M5 |
| 大纲面板、字数统计 | M3（大纲）、M5（字数） |
| 焦点模式/打字机模式 | M5 可选 |
| 源码模式切换 | M2 |

## 6. 测试文档（`fixtures/docs/`）

| 文件 | 覆盖内容 |
|---|---|
| `01-typora-showcase.md` | 综合：front matter、各级标题、强调/删除线/高亮/上下标、列表与任务、引用嵌套、表格对齐、链接与引用式链接、图片（本地 png/svg/webp）、行内代码、代码块、脚注、`[TOC]`、`<details>`、emoji、转义、分隔线 |
| `02-math.md` | 行内与块级公式：分式、根式、求和积分、矩阵、`cases`、`aligned`、`array`、`\tag`、希腊字母与运算符、上下标堆叠、长公式（缩放）、CJK 与公式混排、错误公式（1 例，标记 `known_error`） |
| `03-diagrams.md` | Mermaid：flowchart（含子图与样式）、sequence（含 Note/loop/alt）、class、state、ER、gantt、pie、journey、gitGraph、mindmap、timeline、quadrant、xychart、sankey；旧式 `flow` 与 `sequence` 各 1 例；错误图 1 例（标记 `known_error`） |
| `04-code.md` | 12+ 语言高亮、无语言、超长行、含 CJK 注释、空代码块、行内代码含反引号 |
| `05-large.md` | 生成脚本产出的 5000+ 行 / 800+ 块文档（含 200 个公式与 50 个图表的分布），用于性能与虚拟滚动验证（文件生成后入库或脚本生成，二选一，见 06） |
| `06-edge.md` | 中文/emoji/组合字符换行、超长单词、嵌套引用+列表+代码、HTML 白名单与未知标签、引用式链接缺失、脚注重复引用、空文档、仅 front matter、CRLF、BOM、`$$` 跨段、行尾空格 |

每篇文档配 `fixtures/docs/expectations/<name>.json`，供测试断言，例如：

```json
{
  "math_inline": 18, "math_block": 12, "diagrams": 14,
  "code_blocks": 3, "tables": 1, "footnotes": 2,
  "expected_errors": [{ "kind": "math", "index": 11 }]
}
```

截图场景清单见 [06-testing.md](06-testing.md) §3。
