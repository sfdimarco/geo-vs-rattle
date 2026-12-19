/* count_copies: preload over geo_bench; prints how many memcpy/memmove calls and bytes it made.
 *   gcc -O2 -fno-builtin -shared -fPIC -o count_copies.so count_copies.c -ldl */
#define _GNU_SOURCE
#include <stddef.h>
#include <stdio.h>
static unsigned long calls, bytes;
static void *move(void *d, const void *s, size_t n) {
    calls++; bytes += n;
    char *a = d; const char *b = s;
    if (a < b) for (size_t i = 0; i < n; i++) { a[i] = b[i]; __asm__ volatile("" ::: "memory"); }
    else while (n--) { a[n] = b[n]; __asm__ volatile("" ::: "memory"); }
    return d;
}
void *memcpy(void *d, const void *s, size_t n) { return move(d, s, n); }
void *memmove(void *d, const void *s, size_t n) { return move(d, s, n); }
__attribute__((destructor)) static void show(void) { unsigned long c = calls, b = bytes; fprintf(stderr, "copies %lu %lu\n", c, b); }
