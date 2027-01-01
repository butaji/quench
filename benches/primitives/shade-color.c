// The same colors as plain structs returned by value: one shade per round, five arithmetic steps, no heap objects.
#include <stdio.h>
#include <stdlib.h>
#include <math.h>

typedef struct {
  double red, green, blue;
} Color;

static Color multiplyScalar(Color c, double f) { return (Color){c.red * f, c.green * f, c.blue * f}; }
static Color add(Color a, Color b) { return (Color){a.red + b.red, a.green + b.green, a.blue + b.blue}; }
static Color multiply(Color a, Color b) { return (Color){a.red * b.red, a.green * b.green, a.blue * b.blue}; }
static Color blend(Color a, Color b, double w) {
  return (Color){a.red + (b.red - a.red) * w, a.green + (b.green - a.green) * w, a.blue + (b.blue - a.blue) * w};
}
static double clamp01(double x) {
  double t = x > 0 ? x : 0;
  return t < 1 ? t : 1;
}
static Color limit(Color c) { return (Color){clamp01(c.red), clamp01(c.green), clamp01(c.blue)}; }

int main(int count, char **args) {
  long rounds = atol(args[1]);
  Color tint = {0.1, 0.2, 0.3};
  double total = 0;
  for (long k = 0; k < rounds; k++) {
    Color base = {(k % 11) / 10.0, (k % 7) / 10.0, (k % 5) / 10.0};
    Color c = limit(blend(multiply(add(multiplyScalar(base, (k % 9) / 4.0 + 0.5), tint), base), base, 0.25));
    total += c.red + c.green + c.blue;
  }
  printf("%.0f\n", floor(total * 1000));
}
