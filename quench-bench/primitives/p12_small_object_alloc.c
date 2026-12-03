// OPS_PER_ITER=600000
// C analogue of p12_small_object_alloc.js: malloc/free of the same Color, Ray and Hit records through NOINL
// constructors, the heap churn that the JS object allocations stand for.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct Color { int32_t r, g, b; } Color;
typedef struct Ray { int32_t x, depth; struct Ray *next; } Ray;
typedef struct Hit { int32_t dist; Color *color; Ray *ray; struct Hit *next; } Hit;

static int32_t wrap32(int64_t v) { return (int32_t)(uint32_t)v; }

static Color *NOINL new_color(int32_t r, int32_t g, int32_t b) {
  Color *c = malloc(sizeof *c);
  c->r = r; c->g = g; c->b = b;
  return c;
}
static Ray *NOINL new_ray(int32_t x, int32_t depth, Ray *next) {
  Ray *ray = malloc(sizeof *ray);
  ray->x = x; ray->depth = depth; ray->next = next;
  return ray;
}
static Hit *NOINL new_hit(int32_t dist, Color *color, Ray *ray, Hit *next) {
  Hit *h = malloc(sizeof *h);
  h->dist = dist; h->color = color; h->ray = ray; h->next = next;
  return h;
}

static int32_t run_iter(void) {
  int32_t acc = 0;
  Hit *head = NULL;
  for (int32_t i = 0; i < 100000; i++) {
    BODY_BARRIER();
    Color *c = new_color(i & 255, (i >> 3) & 255, (i >> 5) & 255);
    Ray *r0 = new_ray(i, 0, NULL);
    Ray *r1 = new_ray(c->r + c->g, 1, r0);
    Hit *h0 = new_hit(c->b, c, r1, NULL);
    Hit *h1 = new_hit(r0->x, c, r0, h0);
    head = new_hit(h1->dist + h0->dist, c, r1, h1);
    ESCAPE(head);
    acc = wrap32((int64_t)acc + head->dist + head->next->dist + head->next->next->ray->depth
                 + head->color->g + head->ray->depth);
    free(head);
    free(h1);
    free(h0);
    free(r1);
    free(r0);
    free(c);
    head = NULL;
  }
  return acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p12_small_object_alloc %d\n", (int32_t)sum);
  return 0;
}
