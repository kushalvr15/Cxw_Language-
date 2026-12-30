/* Mixed C library for CXW Directive partial-conversion & automatic-bridge testing.
 * Pure functions (mixed_add, mixed_triangle_sum) MUST convert natively in Stage One.
 * Stateful heap/handle functions (mixed_create, mixed_get, mixed_destroy) MUST trigger
 * Stage Two automatic C ABI bridging with E0913 (IncompatibleMemoryModel) recorded.
 * License: Apache-2.0
 */
#include <stdint.h>
#include <stdlib.h>

int64_t mixed_add(int64_t a, int64_t b) {
    return a + b;
}

int64_t mixed_triangle_sum(int64_t n) {
    int64_t acc = 0;
    int64_t i = 1;
    while (i <= n) {
        acc += i;
        i += 1;
    }
    return acc;
}

typedef struct MixedCtx {
    int64_t value;
} MixedCtx;

MixedCtx* mixed_create(int64_t init) {
    MixedCtx* ctx = (MixedCtx*)malloc(sizeof(MixedCtx));
    if (ctx != 0) {
        ctx->value = init;
    }
    return ctx;
}

int64_t mixed_get(MixedCtx* ctx) {
    if (ctx == 0) {
        return -1;
    }
    return ctx->value;
}

void mixed_destroy(MixedCtx* ctx) {
    free(ctx);
}
