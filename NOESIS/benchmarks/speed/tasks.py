"""Fixed CPython comparators. The runner imports only these reviewed functions."""


def affine(x):
    return x * 7 + 3


def series(n):
    return sum(range(1, n + 1)) + 3


def squares(n):
    return sum(i * i for i in range(1, n + 1))


def fib(n):
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + b
    return a


def dot(a, b, c, d, e, f, g, h):
    return a * e + b * f + c * g + d * h


def order(a, b, c, x, y, z):
    total = a * x + b * y + c * z
    return total - 20 if total >= 100 else total
