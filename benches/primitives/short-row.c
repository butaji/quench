// A row of one digit of 28 bits times one digit, added to another number: the squares on the diagonal.
#include <stdio.h>
#include <stdlib.h>

typedef struct { int array[40]; } number;

__attribute__((noinline)) static long multiply_add(const number *t, int i, long x, number *w, int j, long carry, int n) {
  while (--n >= 0) {
    long l = x * t->array[i++] + w->array[j] + carry;
    carry = l >> 28;
    w->array[j++] = l & 0xfffffff;
  }
  return carry;
}

int main(int count, char **args) {
  number a, b = {{0}};
  long sum = 0, rounds = atol(args[1]);
  for (long i = 0; i < 40; i++) a.array[i] = (i * 7654321 + 12345) & 0xfffffff;
  for (long r = 0; r < rounds; r++)
    for (int i = 0; i < 40; i++) sum = (sum + multiply_add(&a, i, a.array[i], &b, i, 0, 1)) & 0xfffffff;
  printf("%ld\n", sum);
}
