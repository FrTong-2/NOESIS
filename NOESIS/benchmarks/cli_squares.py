"""Fixed Python comparator for the end-to-end command timings."""
import sys


def squares(n):
    return sum(i * i for i in range(1, n + 1))


def fib(n):
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + b
    return a


if __name__ == "__main__":
    if sys.argv[1:] == ["fib"]:
        for line in sys.stdin.buffer:
            print(fib(int(line)))
    elif len(sys.argv) > 1:
        print(squares(int(sys.argv[1])))
    else:
        for line in sys.stdin.buffer:
            print(squares(int(line)))
