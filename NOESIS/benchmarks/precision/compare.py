"""Same operations and order as the .ns files. No precomputed answers."""
import sys


def fibonacci(n):
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + b
    return a


def pell(n):
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + 2 * b
    return a


def factorial(n):
    x = 1
    for i in range(1, n + 1):
        x *= i
    return x


def binomial(n):
    x = 1
    for i in range(1, n + 1):
        x = x * (n + i) // i
    return x


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="ascii", newline="\n")
    name = sys.argv[1]
    if name == "signed_mul":
        for line in sys.stdin.buffer:
            a, b = map(int, line.split())
            print(a * b)
    elif name == "signed_div":
        for line in sys.stdin.buffer:
            a, b = map(int, line.split())
            print(a // b)
    else:
        compute = {"fibonacci": fibonacci, "pell": pell, "factorial": factorial,
                   "binomial": binomial}[name]
        for line in sys.stdin.buffer:
            print(compute(int(line)))
