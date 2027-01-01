#include <stdio.h>
#include <stdlib.h>
#include <string.h>
enum { KEEP = 64, LEAVES = 32, NODES = 63, TEXT = 64 };
typedef struct Payload Payload;
struct Payload { int leaf; union { struct { Payload *left, *right; } branch; struct { long array[10]; char *string; } value; } data; };
typedef struct { Payload nodes[NODES]; char strings[LEAVES][TEXT]; size_t next_node, next_string; } Pool;
static Pool pools[KEEP];
static Payload *roots[KEEP];
static long saved[KEEP];
static void decimal_tag(long value, char *out) {
    char reverse[32]; size_t n = 0;
    do { reverse[n++] = (char)('0' + value % 10); value /= 10; } while (value);
    for (size_t i = 0; i < n; i++) out[i] = reverse[n - 1 - i];
    out[n] = 0;
}
static Payload *make_payload(Pool *pool, int depth, const char *tag) {
    if (pool->next_node >= NODES) return NULL;
    Payload *node = &pool->nodes[pool->next_node++];
    if (depth == 0) {
        if (pool->next_string >= LEAVES) return NULL;
        node->leaf = 1;
        for (long i = 0; i < 10; i++) node->data.value.array[i] = i;
        static const char before[] = "String for key ", after[] = " in leaf node";
        char *string = pool->strings[pool->next_string++];
        size_t a = sizeof(before)-1, b = strlen(tag), c = sizeof(after);
        memcpy(string, before, a); memcpy(string+a, tag, b); memcpy(string+a+b, after, c);
        node->data.value.string = string;
    } else {
        node->leaf = 0;
        node->data.branch.left = make_payload(pool, depth-1, tag);
        node->data.branch.right = make_payload(pool, depth-1, tag);
        if (!node->data.branch.left || !node->data.branch.right) return NULL;
    }
    return node;
}
static long payload_sum(const Payload *node) {
    if (node->leaf) { long sum = (long)strlen(node->data.value.string); for (long i=0;i<10;i++) sum += node->data.value.array[i]; return sum; }
    return payload_sum(node->data.branch.left) + payload_sum(node->data.branch.right);
}
#ifndef RETAIN_PAYLOAD
#define RETAIN_PAYLOAD 0
#endif
int main(int argc, char **argv) {
    if (argc != 2) return 2;
    long rounds=atol(argv[1]), sum=0;
    if (rounds<0) return 2;
    for (long i=0;i<rounds;i++) {
        long slot=i%KEEP; Pool *pool=&pools[RETAIN_PAYLOAD?slot:0]; pool->next_node=pool->next_string=0;
        char tag[32]; decimal_tag(i,tag);
        Payload *payload=make_payload(pool,5,tag); if (!payload) return 2;
        long value=payload_sum(payload); sum+=value; saved[slot]=value; roots[slot]=RETAIN_PAYLOAD?payload:NULL;
        __asm__ volatile("" :: "r"(payload) : "memory");
    }
    long retained=0, count=rounds<KEEP?rounds:KEEP;
    for (long i=0;i<count;i++) {
#if RETAIN_PAYLOAD
        retained+=payload_sum(roots[i]);
#else
        retained+=saved[(rounds-count+i)%KEEP];
#endif
    }
    printf("%ld\n",sum+retained);
}
