/* Freestanding Linux I/O. A single transfer reports its exact count,
 * including a short transfer or EOF. No pointers survive the call. */
typedef struct { const unsigned char *p; int n; } spy_text;
typedef struct { int *p; int n; } spy_mem;
typedef unsigned long long result;
enum { IO_ERROR = 5, CHUNK = 4096, AT_CWD = -100 };

#if defined(__x86_64__)
enum { READ = 0, WRITE = 1, OPENAT = 257, CLOSE = 3 };
static long kernel(long nr, long a, long b, long c, long d) {
    register long r10 __asm__("r10") = d;
    long r;
    __asm__ volatile("syscall" : "=a"(r)
        : "a"(nr), "D"(a), "S"(b), "d"(c), "r"(r10)
        : "rcx", "r11", "memory", "cc");
    return r;
}
#elif defined(__aarch64__)
enum { READ = 63, WRITE = 64, OPENAT = 56, CLOSE = 57 };
static long kernel(long nr, long a, long b, long c, long d) {
    register long x0 __asm__("x0") = a;
    register long x1 __asm__("x1") = b;
    register long x2 __asm__("x2") = c;
    register long x3 __asm__("x3") = d;
    register long x8 __asm__("x8") = nr;
    __asm__ volatile("svc 0" : "+r"(x0)
        : "r"(x1), "r"(x2), "r"(x3), "r"(x8) : "memory", "cc");
    return x0;
}
#else
#error unsupported Linux target
#endif

static result count(long n) {
    return n < 0 ? IO_ERROR : (1ULL << 32) | (unsigned)n;
}

static result read_into(long fd, spy_mem dst) {
    unsigned char bytes[CHUNK];
    int limit = dst.n < CHUNK ? dst.n : CHUNK;
    long n = kernel(READ, fd, (long)bytes, limit, 0);
    for (long i = 0; i < n; ++i) dst.p[i] = bytes[i];
    return count(n);
}

result sp___std_io_read(spy_mem dst) {
    return read_into(0, dst);
}

result sp___std_io_write(spy_text text) {
    return count(kernel(WRITE, 1, (long)text.p, text.n, 0));
}

result sp___std_io_write_i32(int value) {
    unsigned char digits[11];
    int i = 11;
    unsigned x = value < 0 ? 0u - (unsigned)value : (unsigned)value;
    do {
        digits[--i] = '0' + (x % 10);
        x /= 10;
    } while (x);
    if (value < 0) digits[--i] = '-';
    return count(kernel(WRITE, 1, (long)(digits + i), 11 - i, 0));
}

result sp___std_io_write_bytes(spy_mem src, int n) {
    unsigned char bytes[CHUNK];
    if (n < 0 || n > src.n || n > CHUNK) return IO_ERROR;
    for (int i = 0; i < n; ++i) {
        if ((unsigned)src.p[i] > 255) return IO_ERROR;
        bytes[i] = (unsigned char)src.p[i];
    }
    return count(kernel(WRITE, 1, (long)bytes, n, 0));
}

static long open_path(spy_text path, int create) {
    /* A slice may end before the literal terminator. Reject embedded
     * NUL and copy exactly the selected bytes to a bounded stack buffer. */
    unsigned char name[CHUNK];
    if (path.n <= 0 || path.n >= CHUNK) return -1;
    for (int i = 0; i < path.n; ++i) {
        if (!path.p[i]) return -1;
        name[i] = path.p[i];
    }
    name[path.n] = 0;
    /* O_WRONLY | O_CREAT | O_EXCL, or O_RDONLY. */
    return kernel(OPENAT, AT_CWD, (long)name, create ? 1 | 64 | 128 : 0, 0600);
}

result sp___std_fs_read(spy_text path, spy_mem dst) {
    long fd = open_path(path, 0);
    if (fd < 0) return IO_ERROR;
    result r = read_into(fd, dst);
    return kernel(CLOSE, fd, 0, 0, 0) < 0 ? IO_ERROR : r;
}

result sp___std_fs_write_new(spy_text path, spy_text text) {
    long fd = open_path(path, 1);
    if (fd < 0) return IO_ERROR;
    long n = kernel(WRITE, fd, (long)text.p, text.n, 0);
    return kernel(CLOSE, fd, 0, 0, 0) < 0 ? IO_ERROR : count(n);
}

/* Encode fd + 1 so descriptor zero is a valid acquisition. The checker
 * carries the open mode and consumes the owner even when close fails. */
static result acquire(spy_text path, int create) {
    long fd = open_path(path, create);
    return fd < 0 ? 0 : (result)fd + 1;
}

result sp___std_fs_open_read(spy_text path) { return acquire(path, 0); }
result sp___std_fs_create_new(spy_text path) { return acquire(path, 1); }

result sp___std_fs_read_into(result handle, spy_mem dst) {
    return read_into((long)handle - 1, dst);
}

result sp___std_fs_write(result handle, spy_text src) {
    return count(kernel(WRITE, (long)handle - 1, (long)src.p, src.n, 0));
}

result sp___std_fs_close(result handle) {
    return count(kernel(CLOSE, (long)handle - 1, 0, 0, 0));
}
