# 06 · 测试与截图验证

## 1. 测试金字塔

| 层 | 对象 | 手段 | 何时 |
|---|---|---|---|
| 单元测试 | core（路径、标签筛选、原子写、锁）、markdown（span 映射、slug、转译器）、render（缓存 key、主题） | `cargo test` + `tempfile` + `proptest`（会话往返、标签集合运算、偏移不变量） | M0 起持续 |
| 解析快照 | `fixtures/docs/*.md` → `ParsedDocument` 摘要 | `insta` 快照；元素计数与 `expectations/*.json` 对照 | M2 起 |
| 渲染单元 | 数学/图表/代码：源码 → 位图或样式区间 | `hatsune-render` 测试：断言成功/失败类别、尺寸范围、非空白像素占比；产物 PNG 入快照（insta 或自建基线） | M3 起 |
| 状态逻辑 | `AppState`、标签页、外部文件转换、会话恢复 | `#[gpui::test]` + `TestAppContext`（无窗口） | M2 起 |
| 视觉回归 | 应用主窗口、侧栏、标签栏、编辑器各场景 | **无头渲染截图** + 像素 diff（见 §3） | M3 起 |
| 端到端流程 | 选文件夹 → 新建 → 编辑 → 自动保存 → 强杀 → 重启恢复；外部文件打开 → 保存 → 转换 | 临时工作区 + 无头 UI harness；部分可降级为 core 层流程测试 | M1（core 层）、M2（UI 层） |
| 性能基准 | 解析、布局、保存、打开大文档 | `criterion`；预算见 §6 | M3 起 |

原则：**core 能用临时目录测的，不放进 UI 测试**；UI 测试只验证视图与编排；视觉回归只对稳定场景做像素基线（字体、缩放、主题、动画全部固定）。

## 2. 测试文档与断言

- 文档见 [05 §6](05-markdown-compat.md)。`05-large.md` 由 `scripts/gen-large.py`（或 Rust 小工具 `hatsune-testkit --gen-large`）确定性生成，种子固定，不手工维护。
- `fixtures/docs/expectations/<name>.json`：解析层断言（元素数量、预期错误）；渲染层断言（无 panic、所有非预期错误数为 0）。
- 一致性测试：同一个源文本，解析 → 序列化"源区间覆盖检查"（所有块的 span 不重叠、按序、位于源长度内，且拼接覆盖全部非空行）——这是防止偏移 bug 的核心不变量，用 proptest 随机生成 Markdown 片段验证。

## 3. 截图验证方案（重点）

GPUI 0.3 自带视觉测试基础设施：`HeadlessAppContext` + `gpui_platform::current_headless_renderer`（Linux 走 wgpu）+ `Window::render_to_image()` 可在不显示窗口的情况下把当前帧渲染成 BGRA 图像。测试分两条路径，优先路径 A。

### 3.1 路径 A：无头渲染（主路径，CI 可跑）

1. 在 `hatsune-ui/tests/visual_tests.rs` 中，为每个场景构建真实的应用视图（真实 `AppState` + 临时工作区 + 指定 fixture 文档），窗口固定为 1280×800 逻辑像素，缩放 1.0 / 2.0 可选，主题 light / dark。
2. 关闭干扰因素：隐藏光标闪烁（测试模式不显示插入符，或固定显示）、关闭动画与过渡、禁用滚动条渐隐、固定内嵌测试字体、等待渲染队列空闲（数学/图表全部完成）后再取帧。
3. `window.render_to_image()` → BGRA 像素 → PNG 写入 `tests/snapshots/<scene>@{theme}@{scale}.png`。
4. 与基线比较：`hatsune-testkit::visual::compare(actual, baseline)`：
   - 通道差 > 8/255 记为差异像素；差异像素占比 > 0.10% 或任一 16×16 区块差异 > 2% 则失败（阈值写在测试里，可按场景放宽并在基线旁注明原因）；
   - 尺寸不一致直接失败；
   - 失败时输出 `out/diff/<scene>.png`（差异高亮）与 `out/actual/<scene>.png`，测试输出前 N 个差异区域坐标。
5. 更新基线：`UPDATE_SNAPSHOTS=1 cargo test -p hatsune-ui --test visual_tests`（生成的图片需人工/模型复核后提交）。

### 3.2 路径 B：真实窗口截图（后备与补充）

`hatsune` 二进制支持截图模式：

```
hatsune --workspace <dir> --file fixtures/docs/02-math.md \
        --mode wysiwyg --theme light --size 1280x800 \
        --scroll <block> --wait-render --screenshot out/math.png --exit-after-shot
```

行为：打开工作区与文件 → 等待渲染队列空闲（最多 5s）→ 读回窗口帧存 PNG → 打印 `READY <path>` → 退出。在 Xvfb 下运行（`scripts/screenshot.sh`：`Xvfb :99 -screen 0 1440x900x24 &` → 启动应用 → 等待 `READY` 或 `import -display :99 -window root` → 结束），Wayland/WSLg 下优先路径 A。

### 3.3 场景清单（`tests/snapshots/`）

| 场景 | 内容 | 验证点 |
|---|---|---|
| `welcome` | 欢迎页 | 只有两个动作，布局居中，中文渲染 |
| `workspace-tree-light` / `-dark` | 示例工作区（文件树 + 标签点 + 外部组 + 打开一个文档） | 文件树缩进、标签筛选条、外部文件小箭头标志、标签栏 |
| `typora-showcase` | `01-typora-showcase.md` 首屏 | 标题层级、列表/任务、表格对齐、脚注、TOC、高亮/上下标 |
| `math` | `02-math.md` 分屏滚动到公式区（top / middle / bottom 三张） | 公式居中、基线对齐、矩阵/对齐环境、长公式缩放、错误公式样式 |
| `diagrams` | `03-diagrams.md` 滚动覆盖 14+ 图（每屏一张） | 各图类型渲染、宽度自适应、旧式转译、错误图提示 |
| `code` | `04-code.md` | 高亮配色、超长行、行内代码含反引号 |
| `edge` | `06-edge.md` | 中文/emoji 换行、嵌套结构、HTML 白名单、CRLF/BOM 不影响显示 |
| `source-mode` | 同一文档源码模式 | 等宽字体、语法高亮、行号关闭 |
| `tag-filter` | 选中一个标签后的侧栏 | 虚拟视图保留目录层级、不改变磁盘 |
| `external-badge` | 打开外部文件 | 标志与普通文件可区分 |
| `large-*` | `05-large.md` 顶部/中部 | 虚拟滚动无空白块、滚动条、性能计数（不比对像素） |

每个场景至少 light 主题一张；关键场景（workspace-tree、typora-showcase、math、diagrams）同时 dark。

### 3.4 人工/模型复核

基线首次生成或变更时，由我（Claude）通过读取 PNG 图片直接检查版面：对照 `docs/05-markdown-compat.md` 的兼容矩阵逐项勾选，检查错位、溢出、缺字（豆腐块）、公式基线、图表宽度、中文字体回退。检查结论写入 PR 描述或提交信息，附截图路径。

## 4. 端到端流程场景

1. **首启**：无 `last_workspace` → 欢迎页 → 选择临时文件夹 → `.hatsune/` 被创建，`workspace.json` 存在且 `version=1`。
2. **新建与实时保存**：新建 `Untitled.md` → 输入文本 → 250ms 后磁盘文件内容一致；500ms 内强杀（模拟：不调用 flush 直接丢弃进程状态）→ 若已过 debounce 则正式文件已写；若未过 → `recovery/` 中存在 journal，重启打开恢复。
3. **会话恢复**：打开两个文档、滚动、设置标签筛选、调整侧栏宽度 → 退出 → 重启 → 标签顺序、激活项、光标、滚动块、筛选、窗口尺寸一致。
4. **外部文件**：在临时目录创建外部 md → 通过 API 打开 → 编辑并自动保存到原路径 → 转换为内部文件 → 文件出现在工作区目标目录、原路径不存在、标签元数据迁移、标签栏 `origin` 变为 internal。
5. **外部程序修改**：修改磁盘文件（非脏）→ 视图自动刷新；脏时修改 → 产生冲突状态而不覆盖。
6. **标签**：打标/取消 → `workspace.json` 更新、`.md` 字节不变；筛选 `all`/`any`/未标记结果正确；删除标签定义后文件关联清理。
7. **锁**：第二个实例打开同一工作区 → 被拒绝并聚焦第一个（或提示）。
8. **孤立元数据**：磁盘删除文件 → 文件树移除该节点；保存后 `files` 中孤儿条目清理。

## 5. 本机（当前 WSL2）环境现状与准备

已探明（2026-12-24）：

- Rust 1.93.1（stable）——M0 需 `rustup update stable`（merman 0.13 要求 ≥1.95）。
- 有 WSLg：`DISPLAY=:0`、`WAYLAND_DISPLAY=wayland-0`、`/dev/dxg`（GPU 半虚拟化）。
- 有：`Xvfb`、ImageMagick `import`、`ffmpeg`、`fc-list`（291 个字体，含 WenQuanYi Zen Hei，无 Noto CJK）。
- **缺**：`libvulkan1`、任何 Vulkan ICD / `vulkaninfo`、`libxkbcommon-dev` 等开发包（构建 GPUI 时需要）。Node 22 可用（仅用于可选的参考渲染对照，不是运行时依赖）。

准备步骤（写入 `scripts/setup-linux-deps.sh`）：

```sh
sudo apt update
sudo apt install -y build-essential pkg-config libfontconfig-dev \
  libwayland-dev libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev \
  libvulkan1 mesa-vulkan-drivers vulkan-tools fonts-noto-cjk
```

- **Vulkan 适配验证（M0 第一件事）**：`vulkaninfo --summary` 看是否有可用设备。WSL2 下可能的可用来源：Mesa lavapipe（软件 Vulkan，`mesa-vulkan-drivers` 提供，确定可用但慢）或 d3d12/DZN（`/dev/dxg` + `libd3d12.so` 在 `/usr/lib/wsl/lib`，需 ICD 清单，非确定）。
- 若 Vulkan 完全不可用：第一后备是 wgpu 的 GL 后端（Mesa llvmpipe + Xvfb/EGL）；第二后备是在 Windows 侧执行截图脚本；第三后备是只跑没截图部分的单元测试并把视觉基线更新留给有 GPU 的环境。无头渲染同样依赖该适配器，因此 M0 就要跑通"渲染一张图"。
- 字体：测试基线要求确定性 → 内嵌测试字体（拉丁 + 等宽）+ 安装 `fonts-noto-cjk` 作为中文回退；基线旁记录所用字体版本。

## 6. 性能预算与基准

| 操作 | 预算（开发机，release） | 测量方式 |
|---|---|---|
| 打开 5000 行 / 800 块文档到首帧 | < 150 ms | `criterion` + app 内 tracing 计时 |
| 按键到下一帧绘制（GPU 路径） | < 16 ms（p95） | frame timing 日志 |
| 自动保存 100 KB 文档（原子写） | < 5 ms | bench |
| 解析 1 MB Markdown | < 30 ms | bench |
| 数学公式单次渲染（katex-native + resvg，1×） | < 10 ms（中位数 ~1 ms 级） | bench |
| 滚动 5000 行文档 | 无长帧（> 50 ms） | 手动 + 计时日志 |

## 7. CI（后补）

- Ubuntu：安装依赖 + Vulkan（lavapipe）+ 字体 → `cargo test --workspace` → `cargo test -p hatsune-ui --test visual_tests`（无头截图对比）→ 上传 `out/`（diff 图与截图）作为产物。
- macOS / Windows：`cargo check --workspace` + 单元测试；视觉基线按平台分别存放或仅在 Linux 生成主基线（渲染差异由 `gpui_visual_tests` 的跨平台经验提示：字体度量不同，平台基线分开）。
