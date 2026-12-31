def f(x):
    a, b = 0, 1
    while x:
        a, b = b, a + b
        x -= 1
    return a + 3
