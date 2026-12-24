# 数学公式测试（KaTeX）

## 行内公式

欧拉公式 $e^{i\pi} + 1 = 0$，二次求根公式 $x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}$，以及中文混排：当 $\alpha \to 0$ 时，$\lim_{n \to \infty} \left(1 + \frac{1}{n}\right)^n = e$。

希腊字母与算子：$\sum_{i=1}^n i = \frac{n(n+1)}{2}$，$\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}$，$\nabla \times \mathbf{E} = -\frac{\partial \mathbf{B}}{\partial t}$。

上下标堆叠：$A_{i,j}^{(k)}$ 与 $x_1^{y_2}$。

## 块级公式

$$
\int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi} \tag{1}
$$

$$
\begin{aligned}
f(x) &= (a + b)^2 \\
     &= a^2 + 2ab + b^2
\end{aligned} \tag{2}
$$

$$
A = \begin{pmatrix}
a_{11} & a_{12} & a_{13} \\
a_{21} & a_{22} & a_{23} \\
a_{31} & a_{32} & a_{33}
\end{pmatrix}
$$

$$
f(n) = \begin{cases}
n / 2 & \text{if } n \text{ is even} \\
3n + 1 & \text{if } n \text{ is odd}
\end{cases}
$$

$$
\begin{array}{c|cc}
 & 0 & 1 \\ \hline
0 & 0 & 1 \\
1 & 1 & 0
\end{array}
$$

长公式缩放测试：

$$
\mathcal{L}(\theta) = \sum_{i=1}^{N} \left[ y_i \log \sigma(w^\top x_i + b) + (1 - y_i) \log (1 - \sigma(w^\top x_i + b)) \right] + \frac{\lambda}{2} \|w\|_2^2 + \gamma \sum_{j=1}^{D} |w_j|
$$

## 预期错误公式（known_error）

$$
\frac{1}{2 + \unknowncommand{broken
$$
