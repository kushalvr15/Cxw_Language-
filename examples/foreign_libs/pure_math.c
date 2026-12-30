/* MIT License - Pure C numeric library (Level A convertible to native CXW) */
#include <stdint.h>

int64_t poly_eval(int64_t x) {
    return (3 * x * x) + (2 * x) + 7;
}

int64_t abs_diff(int64_t a, int64_t b) {
    if (a >= b) {
        return a - b;
    } else {
        return b - a;
    }
}

int64_t collatz_steps(int64_t n) {
    int64_t steps = 0;
    while (n > 1) {
        if ((n % 2) == 0) {
            n = n / 2;
        } else {
            n = (3 * n) + 1;
        }
        steps += 1;
    }
    return steps;
}
