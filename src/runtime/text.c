/* Literal storage lives for the program's lifetime. Every input is already
 * UTF-8, so an interior boundary is legal precisely at a leading byte. */
typedef struct { const unsigned char *p; int n; } spy_text;

int sp___std_text_equal(spy_text a, spy_text b) {
    if (a.n != b.n) return 0;
    for (int i = 0; i < a.n; ++i)
        if (a.p[i] != b.p[i]) return 0;
    return 1;
}

unsigned long long sp___std_text_byte_at(spy_text s, int i) {
    return i >= 0 && i < s.n ? (1ULL << 32) | s.p[i] : 0;
}

static int boundary(spy_text s, int i) {
    return i == s.n || (s.p[i] & 0xc0) != 0x80;
}

spy_text sp___std_text_slice(spy_text s, int lo, int hi) {
    if (lo < 0 || hi < lo || hi > s.n || !boundary(s, lo) || !boundary(s, hi))
        return (spy_text){0, -1};
    return (spy_text){s.p + lo, hi - lo};
}
