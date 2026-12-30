/* Apache-2.0 License - Stateful opaque-handle C library using malloc/free (Level B) */
#include "stateful_vault.h"
#include <stdlib.h>

struct Vault {
    int64_t value;
};

Vault *vault_open(int64_t seed) {
    Vault *v = (Vault *)malloc(sizeof(Vault));
    if (v != NULL) {
        v->value = seed;
    }
    return v;
}

int64_t vault_add(Vault *v, int64_t delta) {
    if (v == NULL) {
        return 0;
    }
    v->value += delta;
    return v->value;
}

int64_t vault_get(const Vault *v) {
    if (v == NULL) {
        return 0;
    }
    return v->value;
}

void vault_close(Vault *v) {
    free(v);
}
