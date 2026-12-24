# 图表渲染测试（Mermaid / flow / sequence）

## Flowchart

```mermaid
flowchart TD
    A[启动 Hatsune] --> B{是否有上次工作区?}
    B -->|是| C[打开工作区]
    B -->|否| D[显示欢迎页]
    subgraph 保存管线
      C --> E[250ms 防抖]
      E --> F[原子写盘]
    end
```

## Sequence Diagram

```mermaid
sequenceDiagram
    participant U as User
    participant E as Editor
    participant S as SaveCoordinator
    U->>E: 输入文本
    E->>S: mark_dirty()
    Note right of S: 250ms debounce
    S-->>E: SaveOutcome::Saved
```

## Class Diagram

```mermaid
classDiagram
    class Workspace {
      +PathBuf root
      +WorkspaceMeta meta
      +open()
      +save_meta()
    }
    class TagManager {
      +create_tag()
      +filter_tree()
    }
    Workspace --> TagManager
```

## State Diagram

```mermaid
stateDiagram-v2
    [*] --> Clean
    Clean --> Dirty : edit
    Dirty --> Clean : autosave
    Dirty --> Conflict : external_modify
    Conflict --> Clean : resolve
```

## ER Diagram

```mermaid
erDiagram
    WORKSPACE ||--o{ DOCUMENT : contains
    DOCUMENT }o--o{ TAG : tagged_with
```

## Gantt

```mermaid
gantt
    title Hatsune Roadmap
    dateFormat  YYYY-MM-DD
    section Core
    M1 Core       :done, 2026-12-01, 5d
    M2 UI MVP     :active, 2026-12-06, 7d
```

## Pie Chart

```mermaid
pie title Crate Share
    "Core" : 25
    "Markdown" : 20
    "Render" : 25
    "UI" : 30
```

## Git Graph

```mermaid
gitGraph
    commit
    branch feat/render
    checkout feat/render
    commit
    checkout main
    merge feat/render
```

## Mindmap

```mermaid
mindmap
  root((Hatsune))
    Core
      Workspace
      Tags
    Render
      Math
      Diagrams
```

## Timeline

```mermaid
timeline
    title Milestones
    M1 : Core Workspace
    M2 : Editor MVP
    M3 : Render Pipeline
```

## 旧式 Flowchart（```flow 转译）

```flow
st=>start: Start
op=>operation: Parse Markdown
cond=>condition: Valid?
e=>end: Render
st->op->cond
cond(yes)->e
cond(no)->op
```

## 旧式时序图（```sequence 转译）

```sequence
participant Alice
participant Bob
Alice->Bob: Hello Bob
Bob-->Alice: Hi Alice
Note right of Bob: Legacy sequence syntax
```

## 预期错误图表（known_error）

```mermaid
this_is_not_a_valid_diagram_type
    ??? -> !!!
```
