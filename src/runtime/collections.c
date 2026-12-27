/* The handle addresses a stable header. Only an explicit reserve can
 * replace its backing mapping. Capacities are logical elements, bytes
 * for String, and slots for HashMap. mmap takes counts of 32-bit words. */
typedef unsigned long long word;
typedef struct { int *p; int n; } spy_mem;
typedef struct { const unsigned char *p; int n; } spy_text;
typedef struct {
    void *data;
    int len, cap, limit;
} storage;
/* Arena backing can be a declared int array. Access map cells as ints
 * even on the heap so a table never needs an incompatible struct alias. */
enum { STATE, KEY, VALUE, STRIDE };
enum { EMPTY, LIVE, DELETED };
enum layout { VECTOR, STRING, MAP };
enum { BOUNDS = 3, ALLOC_ERROR = 4, MAX_WORDS = 2147483647 };
enum { HEADER = sizeof(storage) / sizeof(int) };
_Static_assert(sizeof(storage) == 24 && sizeof(int) == 4, "storage ABI");

extern int *spy_rt_allocate(int, int);
extern void spy_rt_release(int *, int);

static word success(int payload) {
    return (1ULL << 32) | (unsigned)payload;
}

static int words(enum layout kind, int cap) {
    if (kind == STRING) return cap / 4 + (cap % 4 != 0);
    if (kind == MAP) return cap > MAX_WORDS / STRIDE ? -1 : cap * STRIDE;
    return cap;
}

/* Linear probing always terminates, even if every slot is a tombstone.
 * Keep searching past the first hole for an existing copy of the key. */
static int *probe(int *table, int cap, int key) {
    if (!cap) return 0;
    unsigned hash = (unsigned)key * 2654435761u;
    int i = hash % (unsigned)cap;
    int *hole = 0;
    for (int steps = 0; steps < cap; ++steps) {
        int *slot = table + STRIDE * i;
        if (slot[STATE] == EMPTY) return hole ? hole : slot;
        if (slot[STATE] == LIVE && slot[KEY] == key) return slot;
        if (slot[STATE] == DELETED && !hole) hole = slot;
        if (++i == cap) i = 0;
    }
    return hole;
}

static void copy_live(storage *s, enum layout kind, void *fresh, int cap) {
    /* Nothing fallible remains. New slots start EMPTY in the zeroed
     * mapping. The larger table has room for every live entry. */
    if (kind == MAP) {
        int *old = s->data;
        for (int i = 0; i < s->cap; ++i) {
            int *src = old + STRIDE * i;
            if (src[STATE] != LIVE) continue;
            int *dst = probe(fresh, cap, src[KEY]);
            for (int j = 0; j < STRIDE; ++j) dst[j] = src[j];
        }
    } else if (kind == STRING) {
        unsigned char *dst = fresh, *src = s->data;
        for (int i = 0; i < s->len; ++i) dst[i] = src[i];
    } else {
        int *dst = fresh, *src = s->data;
        for (int i = 0; i < s->len; ++i) dst[i] = src[i];
    }
}

/* A region header lives in the caller frame. The checked bump supplies
 * only the payload. A negative word count forces a non-committing bump,
 * including a reserve request already covered by the old capacity. */
int spy_rt_words(int kind, int cap, word old) {
    if (cap < 0 || (old && cap <= ((storage *)old)->cap)) return -1;
    return words(kind, cap);
}

word spy_rt_region_new(storage *s, spy_mem mem, int cap, int valid) {
    if (!valid) return 0;
    *s = (storage){ .data = mem.p, .cap = cap, .limit = -1 };
    return (word)s;
}

word spy_rt_region_grow(word h, spy_mem mem, int cap, int valid, int kind) {
    storage *s = (storage *)h;
    if (cap < 0) return ALLOC_ERROR;
    if (cap <= s->cap) return success(s->cap);
    if (!valid) return ALLOC_ERROR;
    copy_live(s, kind, mem.p, cap);
    s->data = mem.p;
    s->cap = cap;
    return success(cap);
}

static word reserve(storage *s, enum layout kind, int cap) {
    if (cap < 0 || cap > s->limit) return ALLOC_ERROR;
    if (cap <= s->cap) return success(s->cap);
    int count = words(kind, cap);
    if (count < 0) return ALLOC_ERROR;
    void *fresh = spy_rt_allocate(count, MAX_WORDS);
    if (!fresh) return ALLOC_ERROR;

    copy_live(s, kind, fresh, cap);
    spy_rt_release(s->data, words(kind, s->cap));
    s->data = fresh;
    s->cap = cap;
    return success(cap);
}

static word create(enum layout kind, int limit, int cap) {
    if (cap < 0 || cap > limit || words(kind, cap) < 0) return 0;
    storage *s = (storage *)spy_rt_allocate(HEADER, HEADER);
    if (!s) return 0;
    *s = (storage){ .limit = limit };
    if (reserve(s, kind, cap) == ALLOC_ERROR) {
        spy_rt_release((int *)s, HEADER);
        return 0;
    }
    return (word)s;
}

static int release(storage *s, enum layout kind) {
    if (s->limit < 0) return 0;  /* The region owns both old and new extents. */
    spy_rt_release(s->data, words(kind, s->cap));
    spy_rt_release((int *)s, HEADER);
    return 0;
}

word sp___std_vec_new(int limit, int cap) { return create(VECTOR, limit, cap); }
word sp___std_vec_reserve(word h, int cap) { return reserve((storage *)h, VECTOR, cap); }
int sp___std_vec_release(word h) { return release((storage *)h, VECTOR); }
int sp___std_vec_len(word h) { return ((storage *)h)->len; }
int sp___std_vec_capacity(word h) { return ((storage *)h)->cap; }

spy_mem sp___std_vec_view(word h) {
    storage *s = (storage *)h;
    return (spy_mem){s->data, s->len};
}

word sp___std_vec_get(word h, int i) {
    spy_mem v = sp___std_vec_view(h);
    return (unsigned)i < (unsigned)v.n ? success(v.p[i]) : 0;
}

word sp___std_vec_set(word h, int i, int value) {
    spy_mem v = sp___std_vec_view(h);
    if ((unsigned)i >= (unsigned)v.n) return BOUNDS;
    v.p[i] = value;
    return success(value);
}

word sp___std_vec_push(word h, int value) {
    storage *s = (storage *)h;
    if (s->len == s->cap) return BOUNDS;
    ((int *)s->data)[s->len++] = value;
    return success(s->len);
}

word sp___std_vec_pop(word h) {
    storage *s = (storage *)h;
    if (!s->len) return 0;
    return success(((int *)s->data)[--s->len]);
}

word sp___std_string_new(int limit, int cap) { return create(STRING, limit, cap); }
word sp___std_string_reserve(word h, int cap) { return reserve((storage *)h, STRING, cap); }
int sp___std_string_release(word h) { return release((storage *)h, STRING); }
int sp___std_string_len(word h) { return ((storage *)h)->len; }
int sp___std_string_capacity(word h) { return ((storage *)h)->cap; }

word sp___std_string_append(word h, spy_text src) {
    storage *s = (storage *)h;
    /* Only validated str values enter here. Never append a partial code point. */
    if (src.n > s->cap - s->len) return BOUNDS;
    unsigned char *bytes = s->data;
    for (int i = 0; i < src.n; ++i) bytes[s->len + i] = src.p[i];
    s->len += src.n;
    return success(s->len);
}

word sp___std_string_byte_at(word h, int i) {
    storage *s = (storage *)h;
    if ((unsigned)i >= (unsigned)s->len) return 0;
    return success(((unsigned char *)s->data)[i]);
}

int sp___std_string_equal(word h, spy_text src) {
    storage *s = (storage *)h;
    if (s->len != src.n) return 0;
    unsigned char *bytes = s->data;
    for (int i = 0; i < src.n; ++i) if (bytes[i] != src.p[i]) return 0;
    return 1;
}

word sp___std_map_new(int limit, int cap) { return create(MAP, limit, cap); }
word sp___std_map_reserve(word h, int cap) { return reserve((storage *)h, MAP, cap); }
int sp___std_map_release(word h) { return release((storage *)h, MAP); }
int sp___std_map_len(word h) { return ((storage *)h)->len; }
int sp___std_map_capacity(word h) { return ((storage *)h)->cap; }

word sp___std_map_put(word h, int key, int value) {
    storage *s = (storage *)h;
    int *slot = probe(s->data, s->cap, key);
    if (!slot) return BOUNDS;
    if (slot[STATE] != LIVE) ++s->len;
    slot[STATE] = LIVE;
    slot[KEY] = key;
    slot[VALUE] = value;
    return success(s->len);
}

word sp___std_map_get(word h, int key) {
    storage *s = (storage *)h;
    int *slot = probe(s->data, s->cap, key);
    return slot && slot[STATE] == LIVE ? success(slot[VALUE]) : 0;
}

word sp___std_map_remove(word h, int key) {
    storage *s = (storage *)h;
    int *slot = probe(s->data, s->cap, key);
    if (!slot || slot[STATE] != LIVE) return 0;
    slot[STATE] = DELETED;
    --s->len;
    return success(slot[VALUE]);
}

word sp___std_map_key_at(word h, int i) {
    storage *s = (storage *)h;
    if ((unsigned)i >= (unsigned)s->cap) return 0;
    int *slot = (int *)s->data + STRIDE * i;
    return slot[STATE] == LIVE ? success(slot[KEY]) : 0;
}

int sp___std_vec_clear(word h) { ((storage *)h)->len = 0; return 0; }
int sp___std_string_clear(word h) { ((storage *)h)->len = 0; return 0; }

int sp___std_vec_contains(word h, int value) {
    spy_mem v = sp___std_vec_view(h);
    for (int i = 0; i < v.n; ++i) if (v.p[i] == value) return 1;
    return 0;
}

int sp___std_vec_reverse(word h) {
    spy_mem v = sp___std_vec_view(h);
    for (int i = 0; i < v.n / 2; ++i) {
        int j = v.n - 1 - i, t = v.p[i];
        v.p[i] = v.p[j];
        v.p[j] = t;
    }
    return 0;
}

word sp___std_vec_remove(word h, int index) {
    spy_mem v = sp___std_vec_view(h);
    if ((unsigned)index >= (unsigned)v.n) return 0;
    int old = v.p[index];
    for (int i = index + 1; i < v.n; ++i) v.p[i - 1] = v.p[i];
    --((storage *)h)->len;
    return success(old);
}

int sp___std_string_starts_with(word h, spy_text prefix) {
    storage *s = (storage *)h;
    if (prefix.n > s->len) return 0;
    unsigned char *p = s->data;
    for (int i = 0; i < prefix.n; ++i) if (p[i] != prefix.p[i]) return 0;
    return 1;
}

int sp___std_map_contains_key(word h, int key) {
    return (int)(sp___std_map_get(h, key) >> 32);
}

int sp___std_map_clear(word h) {
    storage *s = (storage *)h;
    int *table = s->data;
    for (int i = 0; i < s->cap; ++i) table[i * STRIDE + STATE] = EMPTY;
    s->len = 0;
    return 0;
}

word sp___std_map_value_at(word h, int i) {
    storage *s = (storage *)h;
    if ((unsigned)i >= (unsigned)s->cap) return 0;
    int *slot = (int *)s->data + i * STRIDE;
    return slot[STATE] == LIVE ? success(slot[VALUE]) : 0;
}

#ifdef SPY_STRING_IO
/* A borrowed pointer stays inside one synchronous write. No dynamic
 * buffer is ever typed as a static str in the source language. */
extern word sp___std_io_write(spy_text);
extern word sp___std_fs_write(word, spy_text);

static spy_text as_text(word h) {
    storage *s = (storage *)h;
    return (spy_text){s->data, s->len};
}

word sp___std_io_write_string(word h) {
    return sp___std_io_write(as_text(h));
}

word sp___std_fs_write_string(word file, word h) {
    return sp___std_fs_write(file, as_text(h));
}
#endif
