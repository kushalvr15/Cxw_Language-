/* Apache-2.0 License - Stateful opaque-handle C library (Level B adapter required) */
#ifndef STATEFUL_VAULT_H
#define STATEFUL_VAULT_H

#include <stdint.h>

typedef struct Vault Vault;

Vault *vault_open(int64_t seed);
int64_t vault_add(Vault *v, int64_t delta);
int64_t vault_get(const Vault *v);
void vault_close(Vault *v);

#endif
