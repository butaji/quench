#include <stdio.h>
#include <stdlib.h>

int main(int count, char **args) {
  static char text[8000];
  long sum = 0, rounds = atol(args[1]);
  for (int i = 0; i < 8000; i++) text[i] = "abc 123 x_y (zz) 45,,"[i % 21];
  for (long r = 0; r < rounds; r++) {
    for (int i = 0; i < 8000; i++) {
      int c = text[i];
      if (c >= '0' && c <= '9') sum++;
      else if ((c | 32) >= 'a' && (c | 32) <= 'z') sum += 2;
    }
    __asm__ volatile("" : : "r"(text) : "memory");
  }
  printf("%ld\n", sum);
}
