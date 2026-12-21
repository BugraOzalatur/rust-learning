#include "cstats.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int64_t cstats_sum(const int32_t *values, size_t len) {
    int64_t total = 0;
    for (size_t i = 0; i < len; i++) total += values[i];
    return total;
}

int cstats_strlen(const char *s, size_t *out) {
    if (s == NULL || out == NULL) return -1;
    *out = strlen(s);
    return 0;
}

int cstats_greet(const char *name, char *buf, size_t cap) {
    return snprintf(buf, cap, "hello, %s", name);
}

long cstats_visit(const int32_t *values, size_t len, cstats_visit_fn cb, void *user_data) {
    for (size_t i = 0; i < len; i++) {
        if (cb(user_data, values[i]) != 0) return (long)i;
    }
    return -1;
}

struct cstats_acc {
    size_t count;
    double mean;
};

cstats_acc *cstats_acc_new(void) {
    cstats_acc *acc = malloc(sizeof *acc);
    if (acc != NULL) {
        acc->count = 0;
        acc->mean = 0.0;
    }
    return acc;
}

void cstats_acc_push(cstats_acc *acc, double x) {
    acc->count += 1;
    acc->mean += (x - acc->mean) / (double)acc->count; /* Welford's running mean */
}

size_t cstats_acc_count(const cstats_acc *acc) { return acc->count; }

double cstats_acc_mean(const cstats_acc *acc) { return acc->count == 0 ? NAN : acc->mean; }

void cstats_acc_free(cstats_acc *acc) { free(acc); }

uint32_t cstats_call_rust_checksum(const char *s) {
    return rust_checksum((const uint8_t *)s, strlen(s));
}
