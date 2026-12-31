// Havlak, DeltaBlue: a map of the program's own: lists of entries in 512 buckets, keys are objects that give their hash. 500 put in, 1,000 asked for.
// One step: one of the 1,000. C takes entries from one block and frees none.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    int id;
} Key;

typedef struct Entry {
    unsigned hash;
    int value;
    Key *key;
    struct Entry *next;
} Entry;

static Entry *buckets[512], pool[500];
static int used;

static unsigned hash_of(Key *key) {
    unsigned hash = key->id;
    return hash ^ hash >> 16;
}

static Entry *find(Key *key, unsigned hash) {
    Entry *entry = buckets[hash & 511];
    while (entry && !(entry->hash == hash && entry->key == key)) entry = entry->next;
    return entry;
}

static void put(Key *key, int value) {
    unsigned hash = hash_of(key);
    Entry *entry = find(key, hash);
    if (!entry) {
        entry = &pool[used++];
        *entry = (Entry){hash, 0, key, buckets[hash & 511]};
        buckets[hash & 511] = entry;
    }
    entry->value = value;
}

int main(int argc, char **argv) {
    static Key *keys[1001];
    long sum = 0;
    for (int i = 1; i <= 1000; i++) {
        keys[i] = malloc(sizeof(Key));
        keys[i]->id = i * 7;
    }
    for (long r = 0, n = atol(argv[1]); r < n; r++) {
        memset(buckets, 0, sizeof buckets);
        used = 0;
        for (int i = 1; i <= 1000; i += 2) put(keys[i], i);
        for (int i = 1; i <= 1000; i++) {
            Entry *entry = find(keys[i], hash_of(keys[i]));
            if (entry) sum += entry->value;
        }
    }
    printf("%ld\n", sum);
}
