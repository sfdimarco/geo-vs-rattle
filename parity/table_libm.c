/* table_libm: preload over geo_bench to learn, or to replace, every math call it makes.
 *
 *   TABLE_OUT=calls.bin  record each distinct (function, x, y), using glibc's own answers
 *   TABLE_IN=table.bin   answer every call from a table of (function, x, y, result)
 *   both                 the same, and record the calls that the table lacks (a new answer
 *                        from asin gives sin a new input), so that the loop can repeat
 *                        until "0 were missing" and the run used no glibc answer at all
 *
 * rattle_bench's `libm` mode turns the first file into the second with RATTLE's functions.
 * geo_bench, unmodified, then runs on Rattle's math. If it matches rattle_bench on every
 * frame, the two engines differ in nothing but libm. For parity only, never while timing.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef struct { uint64_t f, x, y, r; } E;
static E *T; static uint64_t cap = 1u << 16, n, missing; static int in = -1;
static double (*g1[3])(double); static double (*g2)(double, double);
static uint64_t B(double d) { uint64_t u; memcpy(&u, &d, 8); return u; }
static double D(uint64_t u) { double d; memcpy(&d, &u, 8); return d; }
static E *find(uint64_t f, uint64_t x, uint64_t y) {
    uint64_t h = (x ^ (y * 0x9E3779B97F4A7C15ull) ^ f) * 0xD6E8FEB86659FD93ull; h ^= h >> 32;
    for (h &= cap - 1; T[h].f && !(T[h].f == f && T[h].x == x && T[h].y == y); h = (h + 1) & (cap - 1)) {}
    return &T[h];
}
static void put(E e) {
    if (2 * n >= cap) {
        E *o = T; uint64_t c = cap; cap *= 2; T = calloc(cap, sizeof(E));
        for (uint64_t i = 0; i < c; i++) if (o[i].f) *find(o[i].f, o[i].x, o[i].y) = o[i];
        free(o);
    }
    E *s = find(e.f, e.x, e.y); if (!s->f) n++; *s = e;
}
static void save(void) {
    FILE *o = fopen(getenv("TABLE_OUT"), "wb");
    for (uint64_t i = 0; i < cap; i++) if (T[i].f) fwrite(&T[i], sizeof(E), 1, o);
    fclose(o); fprintf(stderr, "%llu distinct calls, %llu were missing\n",
        (unsigned long long)n, (unsigned long long)missing);
}
static void init(void) {
    T = calloc(cap, sizeof(E));
    g1[0] = dlsym(RTLD_NEXT, "sin"); g1[1] = dlsym(RTLD_NEXT, "cos"); g1[2] = dlsym(RTLD_NEXT, "asin");
    g2 = dlsym(RTLD_NEXT, "pow");
    in = getenv("TABLE_IN") != 0;
    if (getenv("TABLE_OUT")) atexit(save);
    if (!in) return;
    FILE *i = fopen(getenv("TABLE_IN"), "rb"); E e;
    while (fread(&e, sizeof e, 1, i) == 1) put(e);
    fclose(i);
}
static double call(uint64_t f, double x, double y) {
    if (in < 0) init();
    E *e = find(f, B(x), B(y));
    if (e->f) return D(e->r);
    if (in && !getenv("TABLE_OUT")) { fprintf(stderr, "call missing from the table: %d(%a, %a)\n", (int)f, x, y); abort(); }
    missing++;
    double r = f == 4 ? g2(x, y) : g1[f - 1](x);
    put((E){ f, B(x), B(y), B(r) });
    return r;
}
double sin(double x) { return call(1, x, 0); }
double cos(double x) { return call(2, x, 0); }
double asin(double x) { return call(3, x, 0); }
double pow(double x, double y) { return call(4, x, y); }
void sincos(double x, double *s, double *c) { *s = sin(x); *c = cos(x); }
