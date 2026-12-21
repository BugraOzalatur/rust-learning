/* A small C library used by the Rust FFI examples. */
#ifndef CSTATS_H
#define CSTATS_H

#include <stddef.h>
#include <stdint.h>

/* Sum of `len` values. `values` may be NULL only when `len == 0`. */
int64_t cstats_sum(const int32_t *values, size_t len);

/* Writes the length of the NUL-terminated string `s` into *out.
   Returns 0 on success, -1 if `s` or `out` is NULL. */
int cstats_strlen(const char *s, size_t *out);

/* Writes "hello, <name>" (NUL-terminated) into `buf` of capacity `cap`.
   Returns the number of bytes needed *excluding* the NUL, like snprintf.
   If the return value >= cap, the output was truncated. */
int cstats_greet(const char *name, char *buf, size_t cap);

/* Calls `cb(user_data, values[i])` for every element; stops early and returns
   the index if `cb` returns non-zero; returns -1 if it never does. */
typedef int (*cstats_visit_fn)(void *user_data, int32_t value);
long cstats_visit(const int32_t *values, size_t len, cstats_visit_fn cb, void *user_data);

/* Opaque running statistics object, owned by C. */
typedef struct cstats_acc cstats_acc;
cstats_acc *cstats_acc_new(void);       /* NULL on allocation failure */
void cstats_acc_push(cstats_acc *acc, double x);
size_t cstats_acc_count(const cstats_acc *acc);
double cstats_acc_mean(const cstats_acc *acc); /* NaN if empty */
void cstats_acc_free(cstats_acc *acc);  /* NULL is allowed */

/* Implemented in Rust (see src/export.rs) and called from C. */
uint32_t rust_checksum(const uint8_t *data, size_t len);
uint32_t cstats_call_rust_checksum(const char *s);

#endif
