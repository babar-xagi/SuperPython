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
typedef struct { int state, key, value; } entry;
enum { EMPTY, LIVE, DELETED };
enum layout { VECTOR, STRING, MAP };
enum { BOUNDS = 3, ALLOC_ERROR = 4, MAX_WORDS = 2147483647 };
enum { HEADER = sizeof(storage) / sizeof(int), STRIDE = sizeof(entry) / sizeof(int) };
_Static_assert(sizeof(storage) % sizeof(int) == 0 && sizeof(entry) == 12, "storage ABI");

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
static entry *probe(entry *table, int cap, int key) {
    if (!cap) return 0;
    unsigned hash = (unsigned)key * 2654435761u;
    int i = hash % (unsigned)cap;
    entry *hole = 0;
    for (int steps = 0; steps < cap; ++steps) {
        entry *slot = table + i;
        if (slot->state == EMPTY) return hole ? hole : slot;
        if (slot->state == LIVE && slot->key == key) return slot;
        if (slot->state == DELETED && !hole) hole = slot;
        if (++i == cap) i = 0;
    }
    return hole;
}

static word reserve(storage *s, enum layout kind, int cap) {
    if (cap < 0 || cap > s->limit) return ALLOC_ERROR;
    if (cap <= s->cap) return success(s->cap);
    int count = words(kind, cap);
    if (count < 0) return ALLOC_ERROR;
    void *fresh = spy_rt_allocate(count, MAX_WORDS);
    if (!fresh) return ALLOC_ERROR;

    /* Nothing fallible remains. New slots start EMPTY in the zeroed
     * mapping. The larger table has room for every live entry. */
    if (kind == MAP) {
        entry *old = s->data;
        for (int i = 0; i < s->cap; ++i) {
            if (old[i].state == LIVE)
                *probe(fresh, cap, old[i].key) = old[i];
        }
    } else if (kind == STRING) {
        unsigned char *dst = fresh, *src = s->data;
        for (int i = 0; i < s->len; ++i) dst[i] = src[i];
    } else {
        int *dst = fresh, *src = s->data;
        for (int i = 0; i < s->len; ++i) dst[i] = src[i];
    }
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
    entry *slot = probe(s->data, s->cap, key);
    if (!slot) return BOUNDS;
    if (slot->state != LIVE) ++s->len;
    *slot = (entry){LIVE, key, value};
    return success(s->len);
}

word sp___std_map_get(word h, int key) {
    storage *s = (storage *)h;
    entry *slot = probe(s->data, s->cap, key);
    return slot && slot->state == LIVE ? success(slot->value) : 0;
}

word sp___std_map_remove(word h, int key) {
    storage *s = (storage *)h;
    entry *slot = probe(s->data, s->cap, key);
    if (!slot || slot->state != LIVE) return 0;
    slot->state = DELETED;
    --s->len;
    return success(slot->value);
}

word sp___std_map_key_at(word h, int i) {
    storage *s = (storage *)h;
    if ((unsigned)i >= (unsigned)s->cap) return 0;
    entry *slot = (entry *)s->data + i;
    return slot->state == LIVE ? success(slot->key) : 0;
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
