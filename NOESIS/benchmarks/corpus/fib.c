int f(int x) {
    int a = 0, b = 1;
    while (x) {
        int t = a + b;
        a = b;
        b = t;
        --x;
    }
    return a + 3;
}
