import sys


def polynomial(n):
    return sum(i*i*i + 3*i*i + 2*i for i in range(1, n+1))


def formula(n):
    return n*(n+1)*(n+2)*(n+3)//4


def fib(n):
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a+b
    return a


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="ascii", newline="\n")
    compute = {"polynomial": polynomial, "formula": formula, "fib": fib}[sys.argv[1]]
    for line in sys.stdin.buffer:
        print(compute(int(line)))
