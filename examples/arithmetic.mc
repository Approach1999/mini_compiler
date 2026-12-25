int calculate(int a, int b, int c, int d) {
    int x = a + b * (c - d);
    x = -x / 2 + 7 % 3;
    return x;
}

void literals() {
    1.25e-3 * (2E+4 + 0.5);
}
