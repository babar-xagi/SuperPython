/* Link the production container algorithms to a failing allocator. Check
 * logical state as well as outstanding mappings after every rollback. */
#include <assert.h>
#include <stdlib.h>
#include "../../src/runtime/collections.c"

static int available, live;

int *spy_rt_allocate(int n, int limit) {
    assert(n > 0 && n <= limit);
    if (!available) return NULL;
    --available;
    ++live;
    int *p = calloc((size_t)n, sizeof(int));
    assert(p);
    return p;
}

void spy_rt_release(int *p, int n) {
    assert((p == NULL) == (n == 0));
    if (p) --live;
    free(p);
}

int main(void) {
    assert(!sp___std_vec_new(3, 1));  /* No header. */
    available = 1;
    assert(!sp___std_string_new(3, 1));  /* Header only. */
    assert(!live);

    available = 2;
    word h = sp___std_map_new(200, 16);
    assert(h && live == 2);
    assert(sp___std_map_put(h, 0, -1) == success(1));
    assert(sp___std_map_reserve(h, 100) == ALLOC_ERROR);
    assert(live == 2 && sp___std_map_capacity(h) == 16);
    assert(sp___std_map_get(h, 0) == success(-1));

    /* Compare mixed operations with a dense reference model. Multiples
     * of 16 force collisions, including wraparound in small tables. */
    word expected[64] = {success(-1)};
    unsigned seed = 57;
    int size = 1;
    for (int step = 0; step < 5000; ++step) {
        seed = seed * 1664525u + 1013904223u;
        int i = (seed >> 16) % 64, key = i * 16;
        if (step == 2500) {
            available = 1;
            assert(sp___std_map_reserve(h, 73) == success(73));
            assert(live == 2);
        }
        if (seed & 4) {
            assert(sp___std_map_remove(h, key) == expected[i]);
            if (expected[i]) --size;
            expected[i] = 0;
        } else if (size == sp___std_map_capacity(h) && !expected[i]) {
            assert(sp___std_map_put(h, key, step) == BOUNDS);
        } else {
            if (!expected[i]) ++size;
            expected[i] = success(step);
            assert(sp___std_map_put(h, key, step) == success(size));
        }
        assert(sp___std_map_len(h) == size);
        for (int j = 0; j < 64; ++j)
            assert(sp___std_map_get(h, j * 16) == expected[j]);
    }
    sp___std_map_release(h);
    assert(!live);

    /* Headers can sit on the stack while data starts at an odd word in
     * a borrowed int array. No mapping is released by the child owner. */
    storage local;
    int backing[14] = {0};
    int n = spy_rt_words(MAP, 1, 0);
    assert(n == 3);
    h = spy_rt_region_new(&local, (spy_mem){backing + 1, n}, 1, 1);
    assert(h && sp___std_map_put(h, -1, 42) == success(1));
    assert(spy_rt_words(MAP, 1, h) == -1);
    assert(spy_rt_words(MAP, MAX_WORDS, h) == -1);
    assert(spy_rt_region_grow(h, (spy_mem){0}, 3, 0, MAP) == ALLOC_ERROR);
    assert(spy_rt_region_grow(h, (spy_mem){backing + 4, 9}, 3, 1, MAP) == success(3));
    assert(sp___std_map_get(h, -1) == success(42));
    assert(sp___std_map_remove(h, -1) == success(42));
    sp___std_map_release(h);
    assert(!live && !available);
}
