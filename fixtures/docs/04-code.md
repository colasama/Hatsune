# 代码高亮测试

## Rust

```rust
// 中文注释：原子写盘示例
pub fn add(a: i32, b: i32) -> i32 {
    let sum = a + b;
    sum
}
```

## TypeScript

```typescript
interface Note {
  id: string;
  tags: string[];
}
export const countTags = (n: Note): number => n.tags.length;
```

## JavaScript

```javascript
function greet(name) {
  return `Hello, ${name}!`;
}
```

## Python

```python
# 计算斐波那契数列
def fib(n: int) -> int:
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + b
    return a
```

## Go

```go
package main

import "fmt"

func main() {
    fmt.Println("Hatsune")
}
```

## C

```c
#include <stdio.h>
int main(void) {
    printf("hello\n");
    return 0;
}
```

## JSON

```json
{
  "version": 1,
  "tags": ["work", "reading"]
}
```

## YAML

```yaml
name: hatsune
features:
  - autosave
  - typora
```

## TOML

```toml
[editor]
content_width = 720
autosave_debounce_ms = 250
```

## Bash

```bash
#!/usr/bin/env bash
echo "Running Hatsune tests"
```

## HTML & CSS

```html
<div class="editor"><p>Hello</p></div>
```

```css
.editor { max-width: 720px; line-height: 1.65; }
```

## 无语言与空代码块

```
plain text without language tag
super_long_line_without_spaces_0123456789_0123456789_0123456789_0123456789_0123456789_0123456789
```

```rust
```

行内代码含反引号：`` `inline` ``。
