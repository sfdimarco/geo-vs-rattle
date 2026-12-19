/* premapped: run a static-pie executable on a stack that is mapped in full.
 *
 * Rattle's start-up code asks the kernel whether its whole stack is readable. Under
 * Valgrind the answer is no, since Valgrind maps the main stack only as it is touched, and
 * the program stops with SIGTRAP. This loads the UNMODIFIED executable into an ordinary
 * process, builds the stack that execve would have built inside a mapped region, and jumps
 * to its entry point. Used for instruction counts only, never while timing.
 *
 *   gcc -O2 -o premapped premapped.c && valgrind --tool=cachegrind ./premapped PROGRAM ARGS..
 */
#define _GNU_SOURCE
#include <elf.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/mman.h>
#include <unistd.h>
#define STACK (64ul << 20)
#define PAGE 4095ul
int main(int argc, char **argv) {
    int fd = open(argv[1], O_RDONLY);
    Elf64_Ehdr h;
    if (argc < 2 || fd < 0 || pread(fd, &h, sizeof h, 0) != sizeof h || h.e_type != ET_DYN) return 2;
    Elf64_Phdr p[32];
    if (h.e_phnum > 32 || pread(fd, p, h.e_phnum * sizeof *p, h.e_phoff) < 0) return 2;
    uint64_t end = 0, phdr = 0;
    for (int i = 0; i < h.e_phnum; i++)
        if (p[i].p_type == PT_LOAD && p[i].p_vaddr + p[i].p_memsz > end) end = p[i].p_vaddr + p[i].p_memsz;
    char *base = mmap(0, end, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    for (int i = 0; i < h.e_phnum; i++) {
        if (p[i].p_type != PT_LOAD) continue;
        char *a = base + (p[i].p_vaddr & ~PAGE);
        size_t n = ((p[i].p_vaddr + p[i].p_memsz + PAGE) & ~PAGE) - (p[i].p_vaddr & ~PAGE);
        if (mprotect(a, n, PROT_READ | PROT_WRITE)) return 3;
        if (pread(fd, base + p[i].p_vaddr, p[i].p_filesz, p[i].p_offset) != (ssize_t)p[i].p_filesz) return 3;
        int f = p[i].p_flags;
        if (mprotect(a, n, (f & PF_R ? PROT_READ : 0) | (f & PF_W ? PROT_WRITE : 0) | (f & PF_X ? PROT_EXEC : 0))) return 3;
        if (p[i].p_offset <= h.e_phoff && h.e_phoff < p[i].p_offset + p[i].p_filesz)
            phdr = (uint64_t)base + p[i].p_vaddr + h.e_phoff - p[i].p_offset;
    }
    close(fd);
    char *lo = mmap(0, STACK, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    char *s = lo + STACK - 16384;          /* strings, with room above as Linux leaves */
    uint64_t at[64], n = 0, v[64], c = argc - 1;
    uint64_t total = 4096; for (int i = 1; i < argc; i++) total += strlen(argv[i]) + 1;
    s -= total; char *str = s;
    for (uint64_t i = 0; i < c; i++) { v[i] = (uint64_t)str; str = stpcpy(str, argv[i + 1]) + 1; }
    at[n++] = c; for (uint64_t i = 0; i < c; i++) at[n++] = v[i];
    at[n++] = 0; at[n++] = 0;              /* no environment */
    uint64_t ax[][2] = { {AT_PHDR, phdr}, {AT_PHENT, sizeof *p}, {AT_PHNUM, h.e_phnum}, {AT_PAGESZ, 4096},
        {AT_BASE, 0}, {AT_ENTRY, (uint64_t)base + h.e_entry}, {AT_RANDOM, getauxval(AT_RANDOM)},
        {AT_HWCAP, getauxval(AT_HWCAP)}, {AT_SYSINFO_EHDR, getauxval(AT_SYSINFO_EHDR)}, {AT_NULL, 0} };
    for (unsigned i = 0; i < sizeof ax / sizeof *ax; i++) {
        if (ax[i][0] == AT_SYSINFO_EHDR && !ax[i][1]) continue;   /* Valgrind hides the vDSO */
        at[n++] = ax[i][0]; at[n++] = ax[i][1];
    }
    char *sp = (char *)(((uint64_t)s - n * 8) & ~15ul);
    memcpy(sp, at, n * 8);
    __asm__ volatile("mov %0,%%rsp; xor %%edx,%%edx; xor %%ebp,%%ebp; jmp *%1"
                     : : "r"(sp), "r"(base + h.e_entry) : "rdx", "memory");
    __builtin_unreachable();
}
