---
title: Typora 语法综合展示
author: Hatsune
date: 2026-12-24
tags: [docs, showcase]
---

[TOC]

# Typora 语法综合展示

这是一篇用于验证 **Hatsune** 对 CommonMark、GFM 与 Typora 扩展语法兼容性的综合测试文档 :rocket:。

## 文本样式与行内元素

普通段落支持 *斜体*、**粗体**、***粗斜体***、~~删除线~~、==高亮文本==、上标 X^2^、下标 H~2~O、行内代码 `fn main() {}` 以及按键 <kbd>Ctrl</kbd>+<kbd>S</kbd> 与 <u>下划线</u>。

中文强调边界测试：**"引号"**紧接中文，以及 *「书名号」* 文本。

Emoji 短码测试：:smile: :heart: :warning: :tada:，但代码中的 `:smile:` 不应被替换。

转义字符：\*不是斜体\*，\$不是公式\$，HTML 实体：&amp; &#x1F600;。

## 列表与任务

- 无序列表项一
  - 嵌套子项 A
  - 嵌套子项 B
- 无序列表项二

1. 有序列表第一项
2. 有序列表第二项

- [x] 已完成任务
- [ ] 待完成任务

## 引用与嵌套

> 这是一段引用。
>
> > 嵌套引用，内含行内公式 $E = mc^2$ 与 `code`。

## 表格对齐

| 左对齐 | 居中对齐 | 右对齐 |
| :--- | :---: | ---: |
| Alpha | 100 | 99.5% |
| Beta | 200 | 100.0% |

## 链接、图片与脚注

行内链接：[Hatsune 设计文档](../../docs/README.md)，自动链接 <https://example.com>，以及引用式链接 [Ref Link][ref1]。

本地图片：![测试图](../images/sample.svg)

这是一个带脚注的句子[^note1]，以及第二个脚注[^note2]和重复引用[^note1]。

<details>
<summary>点击展开详细信息</summary>
折叠区域内的说明文本。
</details>

---

[ref1]: https://example.org "Example Reference"

[^note1]: 第一条脚注内容。
[^note2]: 第二条脚注内容。
