# 04 · 工作区数据格式

所有工作区元数据位于 `<workspace>/.hatsune/`，`.md` 文件内容不被改写。所有 JSON 写入采用"临时文件 + fsync + rename"原子替换；读取时保留未知字段（`#[serde(flatten)] extra`），保证新版本写出的字段在旧版本打开时不被丢弃。

## 1. `.hatsune/workspace.json`

工作区级元数据，设计为可以随笔记一起提交到 git。

```json
{
  "version": 1,
  "id": "01JGH7Z5X9K3M2Q8V4T6W0A1BC",
  "created_at": "2026-12-24T10:00:00Z",
  "settings": {
    "attachment_mode": "sibling-assets",
    "default_new_file_dir": "",
    "link_update_on_rename": true
  },
  "tags": [
    { "id": "t_work", "name": "工作", "color": "#4f9cf9" },
    { "id": "t_read", "name": "阅读" }
  ],
  "files": {
    "notes/meeting.md": {
      "tags": ["t_work"],
      "pinned": false,
      "created_at": "2026-12-24T10:01:00Z",
      "updated_at": "2026-12-24T10:05:00Z"
    },
    "Index.md": { "tags": ["t_read"] }
  },
  "order": {
    "": ["notes", "Index.md"]
  }
}
```

字段说明：

| 字段 | 说明 |
|---|---|
| `version` | schema 版本；当前 1。读取到更高版本 → 只读打开并提示 |
| `id` | 工作区唯一 id（ULID/ULID 风格），用于缓存 key 与全局最近列表 |
| `settings.attachment_mode` | `sibling-assets`（默认：`<文档名>.assets/` 同级目录，Typora 习惯）或 `workspace-assets`（`.hatsune/assets/<doc-key>/`） |
| `settings.default_new_file_dir` | 新建文件默认目录（相对路径，空 = 根/侧栏选中目录） |
| `tags[].id` | 稳定的标签 id；改名不影响文件关联 |
| `tags[].color` | 可选；缺省时按名称哈希取主题色板 |
| `files` | key 为相对工作区根的 POSIX 路径（`/` 分隔）。文件本身上存在但此处无条目 → 视为无标签 |
| `files[].tags` | 标签 id 列表，去重保序 |
| `files[].pinned` | 侧栏置顶（可选功能，M5） |
| `created_at`/`updated_at` | 首次发现/最近自动保存时间（RFC 3339 UTC） |
| `order` | 目录内手动排序（M5），未列出的按"目录优先 + 自然排序" |

不做的事：不写 `title`、`excerpt`、字数等可派生信息（运行时计算）；不重复存文件内容；不解析/回写 YAML front matter。

## 2. `.hatsune/session.json`

"最后打开时候的样子"，机器本地状态，缺失或损坏时安全退化为默认值。

```json
{
  "version": 1,
  "saved_at": "2026-12-24T10:06:12Z",
  "window": { "width": 1280, "height": 800, "x": 120, "y": 80, "maximized": false },
  "tabs": [
    {
      "origin": "internal",
      "path": "notes/meeting.md",
      "mode": "wysiwyg",
      "cursor": { "anchor": 128, "head": 128 },
      "scroll": { "block": 4, "offset": 12.5 },
      "preview_open": false
    },
    {
      "origin": "external",
      "path": "/home/user/drafts/idea.md",
      "mode": "source",
      "cursor": { "anchor": 0, "head": 0 },
      "scroll": { "block": 0, "offset": 0.0 },
      "preview_open": false
    }
  ],
  "active_tab": 0,
  "sidebar": {
    "visible": true,
    "width": 260,
    "expanded": ["notes"],
    "external_expanded": true,
    "tag_filter": { "tags": ["t_work"], "mode": "all", "include_untagged": false },
    "sort": "name"
  },
  "editor": { "content_width": 720, "font_scale": 1.0 },
  "theme": "system",
  "recent_external": ["/home/user/drafts/idea.md", "/tmp/scratch.md"]
}
```

说明：

- `cursor` 为源文本字节偏移；`scroll.block` 为首个可见块序号，`offset` 为该块内的垂直偏移（逻辑像素）。
- 录制与写盘时机：状态变化 1s 防抖；窗口关闭/退出强制；每 10s 周期兜底。
- 恢复顺序：先恢复窗口几何 → 打开每个 tab（内部文件不存在则跳过；外部文件不存在则跳过并在"外部"分组显示一次"已不可用"提示条，下次保存时剔除）→ 恢复激活 tab、光标、滚动 → 恢复侧栏宽度/展开/标签筛选。
- `tag_filter.mode`：`all`（全部选中标签）| `any`（任一）。

## 3. `.hatsune/recovery/`

崩溃恢复 journal：

- 文件：`recovery/<doc-key>.md`，`doc-key` = 相对路径的哈希（内部）或绝对路径哈希（外部）；配套 `recovery/<doc-key>.json` 记录原路径、基准文件 mtime/size、写入时间。
- 写入时机：文档脏且距上次正式写盘 >500ms 时写一份；正式保存成功后删除。
- 启动恢复：若 `recovery` 中存在对应文件且其内容哈希 ≠ 磁盘文件内容哈希，且被恢复文件自身只是"崩溃前未刷盘"的状态 → 打开文档时以恢复内容载入并标记为"未保存"，状态栏圆点变橙色；用户保存即覆盖，或丢弃即删除 journal。多文档时只在打开对应文档时处理，不弹模态框。

## 4. 缓存目录 `.hatsune/cache/`

- `render/<hash>.png`：数学/图表/内联 SVG 的栅格化结果。hash 输入 = `(渲染器版本, 源码, 显示模式, 字号档, 缩放档, 前景色)`。
- 可随时整目录删除；容量上限（默认 200 MB）按 LRU 淘汰。

## 5. 全局配置 `~/.config/hatsune/config.toml`

```toml
last_workspace = "/home/user/Notes"
theme = "system"            # light | dark | system
font_scale = 1.0
attachment_mode = "sibling-assets"   # 工作区可覆盖
recent_workspaces = ["/home/user/Notes", "/home/user/Work"]

[editor]
content_width = 720
autosave_debounce_ms = 250

[keymap]
# 覆盖项，如 "ctrl+shift+k" = "workspace.convert_external"
```

## 6. 并发、锁与迁移

- **单实例锁**：`.hatsune/lock` 内容 `{"pid": 1234, "started_at": "..."}`。打开时若锁存在且 pid 存活 → 聚焦已有窗口并退出（平台支持时）；pid 不存在 → 视为陈旧锁并接管。
- **原子写**：`write(tmp) → fsync(tmp) → rename(tmp, target) → fsync(dir)`（Windows 上 rename 覆盖由 `std::fs::rename` 处理）。
- **schema 迁移**：`version` 小版本内只加字段；读取时保留未知字段；升级时先备份 `workspace.json.bak` 再改写。
- **路径规范化**：统一 POSIX 分隔符存储；Windows 盘符保留大小写；比较时使用 canonicalize 后的路径。
- **元数据一致性**：文件被外部程序重命名/删除时，watcher 通过 inode/内容哈希尝试匹配旧 key 并迁移 `files` 条目；无法匹配则清理孤儿条目（下次保存时）。
