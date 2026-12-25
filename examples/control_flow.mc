int score(int n) {
    int sum = 0;
    while (n > 0) {
        if (n % 2 == 0) {
            sum = sum + n;
        } else if (n > 1 && 12 / n >= 3) {
            sum = sum + 1;
        } else {
            sum = sum - 1;
        }
        n = n - 1;
    }
    return sum;
}

int main() {
    int x, y;
    x = y = score(5);
    return x == 5 && (y == 0 || 10 / y > 1);
}
