---
edge: true
---

# 边界情况测试

中文与 Emoji 混合换行测试：这是一段包含 👨‍👩‍👧‍👦 与 `supercalifragilisticexpialidocious_supercalifragilisticexpialidocious` 超长单词的段落，用于检验断行与宽度计算。

> 嵌套引用中的列表与代码：
> - 项目 1
>   ```rust
>   let x = 42;
>   ```
> - 项目 2

HTML 白名单与未知标签：<mark>高亮</mark>、<kbd>Esc</kbd>、<script>alert('not executed')</script>、<custom-tag>ignored</custom-tag>。

缺失引用式链接：[broken][does-not-exist]。

脚注重复引用[^a]与再次引用[^a]。

行尾两个空格硬换行测试：  
第二行内容。

[^a]: 共享脚注定义。
