int f(int x) {
    int total = 0;
    while (x) { total += x; --x; }
    return total + 3;
}
