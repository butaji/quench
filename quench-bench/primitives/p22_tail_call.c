// OPS_PER_ITER=1000000
// C analogue of p22_tail_call.js: device_run ends by returning queue_add's result, a sibling call.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

typedef struct Item { int32_t id; struct Item *link; } Item;
typedef struct Queue { Item *head; int32_t count; int32_t held; int32_t last; int32_t first; int32_t total; } Queue;
typedef struct Device { Queue *queue; Item *pending; int32_t runs; int32_t idle; int32_t sets; int32_t last_set; } Device;

static NOINL Item *queue_add(Queue *q, Item *item) {
  if (item->id > 900) { q->held = (q->held + 1) & 0xffff; return q->head; }
  q->count = (q->count + 1) & 0xfffffff;
  item->link = q->head;
  q->last = item->id;
  q->head = item;
  q->total = (q->total + item->id) & 0xfffffff;
  if (q->first == 0) q->first = item->id;
  if (q->count > 100000) q->count = 0;
  return item;
}

static NOINL Item *device_run(Device *d, Item *item) {
  d->runs = (d->runs + 1) & 0xfffffff;
  if (!item) {
    Item *v = d->pending;
    if (!v) { d->idle = (d->idle + 1) & 0xfffffff; return NULL; }
    d->pending = NULL;
    return queue_add(d->queue, v);
  }
  d->pending = item;
  d->sets = (d->sets + 1) & 0xfffffff;
  d->last_set = item->id;
  if (d->sets > 100000) d->sets = 0;
  return item;
}

static Queue queue;
static Device device = {&queue, NULL, 0, 0, 0, 0};

static int32_t run_iter(void) {
  Item *items = malloc(1000 * sizeof *items);
  if (!items) abort();
  for (int32_t k = 0; k < 1000; k++) { items[k].id = k; items[k].link = NULL; }
  uint32_t sum = 0;
  for (int32_t w = 0; w < 1000; w++) {
    for (int32_t k = 0; k < 1000; k += 2) {
      BODY_BARRIER();
      device_run(&device, &items[k]);
      Item *r = device_run(&device, NULL);
      if (r) sum += (uint32_t)r->id;
    }
    queue.head = NULL;
  }
  free(items);
  return (int32_t)(sum + (uint32_t)queue.count + (uint32_t)queue.total + (uint32_t)device.runs + (uint32_t)device.sets);
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t total = 0;
  for (long i = 0; i < n; i++) total += (uint32_t)run_iter();
  printf("p22_tail_call %d\n", (int32_t)total);
  return 0;
}
