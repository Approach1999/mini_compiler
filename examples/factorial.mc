/* Calculate factorial recursively. */

int factorial(int n) {
    if (n <= 1) {
        return 1;
    }

    return n * factorial(n - 1);
}

int main() {
    // Calculate 5!
    int result = factorial(5);
    return result;
}
