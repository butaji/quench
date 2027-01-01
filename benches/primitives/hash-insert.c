// Open addressing in one array, growing when half full.
#include <stdio.h>
#include <stdlib.h>
typedef struct { const void *key; long hash, value; } E;
typedef struct { long name; } B;
typedef struct { E *all; long room, size; } M;
static E *find(E *all, long room, const void *key, long hash) {
    long i = hash & (room - 1);
    while (all[i].key && all[i].key != key) i = (i + 1) & (room - 1);
    return all + i;
}
static void put(M *m, B *key, long value) {
    E *e = find(m->all, m->room, key, key->name);
    if (!e->key) {
        if (++m->size * 2 > m->room) {
            E *more = calloc(2 * m->room, sizeof(E));
            for (long i = 0; i < m->room; i++) if (m->all[i].key) *find(more, 2 * m->room, m->all[i].key, m->all[i].hash) = m->all[i];
            free(m->all);
            m->all = more; m->room *= 2;
            e = find(m->all, m->room, key, key->name);
        }
        e->key = key; e->hash = key->name;
    }
    e->value = value;
}
int main(int c, char **v) {
    static B keys[401];
    for (long i = 1; i <= 400; i++) keys[i].name = i * 5;
    long sum = 0;
    for (long r = atol(v[1]); r > 0; r--) {
        M m = {calloc(32, sizeof(E)), 32, 0};
        for (long i = 1; i <= 400; i++) put(&m, keys + i, -1);
        for (long i = 1; i <= 400; i++) put(&m, keys + i, i + r);
        sum += m.size;
        free(m.all);
    }
    printf("%ld\n", sum);
}
