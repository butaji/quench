/* Copyright 2006-2008 the V8 project authors. All rights reserved.
 * Redistribution and use in source and binary forms, with or without
 * modification, are permitted provided that the following conditions are met:
 *
 *     * Redistributions of source code must retain the above copyright notice,
 *       this list of conditions and the following disclaimer.
 *     * Redistributions in binary form must reproduce the above copyright
 *       notice, this list of conditions and the following disclaimer in the
 *       documentation and/or other materials provided with the distribution.
 *     * Neither the name of Google Inc. nor the names of its contributors may
 *       be used to endorse or promote products derived from this software
 *       without specific prior written permission.
 *
 * THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
 * AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
 * IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
 * ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE
 * LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
 * CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
 * SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
 * INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
 * CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
 * ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
 * POSSIBILITY OF SUCH DAMAGE.
 *
 * Fixed-storage C adaptation of V8 7.0.276.38 benchmarks/richards.js.
 */
/* Fixed-storage Richards scheduler adapted to V8 7.0.276.38 richards.js.
 * Count 1000. Exit status verifies exactly 2322 queues and 928 holds.
 */
#include <stdio.h>
#include <stdlib.h>

#define NONE (-1)
#define TASKS 6
#define PACKETS 8
#define DATA_SIZE 4
#define ID_IDLE 0
#define ID_WORKER 1
#define ID_HANDLER_A 2
#define ID_HANDLER_B 3
#define ID_DEVICE_A 4
#define ID_DEVICE_B 5
#define KIND_DEVICE 0
#define KIND_WORK 1
#define STATE_RUNNING 0
#define STATE_RUNNABLE 1
#define STATE_SUSPENDED 2
#define STATE_HELD 4
#define STATE_SUSPENDED_RUNNABLE (STATE_SUSPENDED | STATE_RUNNABLE)

typedef struct {
  int link, id, kind, datum, data[DATA_SIZE];
} Packet;
typedef struct {
  int id, priority, link, queue, state;
  int v1, v2, work_in, device_in, pending;
} Task;
typedef struct {
  Packet packets[PACKETS];
  Task tasks[TASKS];
  int current, current_id, queue_count, hold_count;
} Scheduler;

static int packet_new(Scheduler *s, int *used, int link, int id, int kind) {
  int p = (*used)++;
  if (p >= PACKETS) return NONE;
  s->packets[p] = (Packet){.link=link, .id=id, .kind=kind};
  return p;
}

static int append(Scheduler *s, int p, int q) {
  s->packets[p].link = NONE;
  if (q == NONE) return p;
  int tail = q;
  while (s->packets[tail].link != NONE) tail = s->packets[tail].link;
  s->packets[tail].link = p;
  return q;
}

static int queue_packet(Scheduler *s, int p) {
  int id = s->packets[p].id;
  Task *to = &s->tasks[id];
  s->queue_count++;
  s->packets[p].link = NONE;
  s->packets[p].id = s->current_id;
  if (to->queue == NONE) {
    to->queue = p;
    to->state |= STATE_RUNNABLE;
    if (to->priority > s->tasks[s->current].priority) return id;
  } else {
    to->queue = append(s, p, to->queue);
  }
  return s->current;
}

static int release_task(Scheduler *s, int id) {
  Task *t = &s->tasks[id];
  t->state &= ~STATE_HELD;
  return t->priority > s->tasks[s->current].priority ? id : s->current;
}

static int hold_current(Scheduler *s) {
  s->hold_count++;
  s->tasks[s->current].state |= STATE_HELD;
  return s->tasks[s->current].link;
}

static int suspend_current(Scheduler *s) {
  s->tasks[s->current].state |= STATE_SUSPENDED;
  return s->current;
}

static int run_task(Scheduler *s, int id, int packet) {
  Task *t = &s->tasks[id];
  int p, n;
  switch (id) {
    case ID_IDLE:
      if (--t->v2 == 0) return hold_current(s);
      if ((t->v1 & 1) == 0) {
        t->v1 >>= 1;
        return release_task(s, ID_DEVICE_A);
      }
      t->v1 = (t->v1 >> 1) ^ 0xD008;
      return release_task(s, ID_DEVICE_B);
    case ID_WORKER:
      if (packet == NONE) return suspend_current(s);
      t->v1 = t->v1 == ID_HANDLER_A ? ID_HANDLER_B : ID_HANDLER_A;
      s->packets[packet].id = t->v1;
      s->packets[packet].datum = 0;
      for (int i = 0; i < DATA_SIZE; i++) {
        if (++t->v2 > 26) t->v2 = 1;
        s->packets[packet].data[i] = t->v2;
      }
      return queue_packet(s, packet);
    case ID_HANDLER_A:
    case ID_HANDLER_B:
      if (packet != NONE) {
        if (s->packets[packet].kind == KIND_WORK)
          t->work_in = append(s, packet, t->work_in);
        else
          t->device_in = append(s, packet, t->device_in);
      }
      if (t->work_in != NONE) {
        p = t->work_in;
        n = s->packets[p].datum;
        if (n < DATA_SIZE && t->device_in != NONE) {
          int d = t->device_in;
          t->device_in = s->packets[d].link;
          s->packets[d].datum = s->packets[p].data[n];
          s->packets[p].datum = n + 1;
          return queue_packet(s, d);
        }
        if (n >= DATA_SIZE) {
          t->work_in = s->packets[p].link;
          return queue_packet(s, p);
        }
      }
      return suspend_current(s);
    case ID_DEVICE_A:
    case ID_DEVICE_B:
      if (packet == NONE) {
        if (t->pending == NONE) return suspend_current(s);
        p = t->pending;
        t->pending = NONE;
        return queue_packet(s, p);
      }
      t->pending = packet;
      return hold_current(s);
  }
  return NONE;
}

static int run_once(void) {
  Scheduler s = {0};
  int used = 0;
  int worker = packet_new(&s, &used, NONE, ID_WORKER, KIND_WORK);
  worker = packet_new(&s, &used, worker, ID_WORKER, KIND_WORK);
  int ha = packet_new(&s, &used, NONE, ID_DEVICE_A, KIND_DEVICE);
  ha = packet_new(&s, &used, ha, ID_DEVICE_A, KIND_DEVICE);
  ha = packet_new(&s, &used, ha, ID_DEVICE_A, KIND_DEVICE);
  int hb = packet_new(&s, &used, NONE, ID_DEVICE_B, KIND_DEVICE);
  hb = packet_new(&s, &used, hb, ID_DEVICE_B, KIND_DEVICE);
  hb = packet_new(&s, &used, hb, ID_DEVICE_B, KIND_DEVICE);
  s.tasks[ID_IDLE] = (Task){.id=ID_IDLE,.priority=0,.link=NONE,.queue=NONE,.state=STATE_RUNNING,.v1=1,.v2=1000};
  s.tasks[ID_WORKER] = (Task){.id=ID_WORKER,.priority=1000,.link=ID_IDLE,.queue=worker,.state=STATE_SUSPENDED_RUNNABLE,.v1=ID_HANDLER_A,.v2=0};
  s.tasks[ID_HANDLER_A] = (Task){.id=ID_HANDLER_A,.priority=2000,.link=ID_WORKER,.queue=ha,.state=STATE_SUSPENDED_RUNNABLE,.work_in=NONE,.device_in=NONE};
  s.tasks[ID_HANDLER_B] = (Task){.id=ID_HANDLER_B,.priority=3000,.link=ID_HANDLER_A,.queue=hb,.state=STATE_SUSPENDED_RUNNABLE,.work_in=NONE,.device_in=NONE};
  s.tasks[ID_DEVICE_A] = (Task){.id=ID_DEVICE_A,.priority=4000,.link=ID_HANDLER_B,.queue=NONE,.state=STATE_SUSPENDED,.pending=NONE};
  s.tasks[ID_DEVICE_B] = (Task){.id=ID_DEVICE_B,.priority=5000,.link=ID_DEVICE_A,.queue=NONE,.state=STATE_SUSPENDED,.pending=NONE};

  int current = ID_DEVICE_B;
  while (current != NONE) {
    s.current = current;
    Task *t = &s.tasks[current];
    if ((t->state & STATE_HELD) || t->state == STATE_SUSPENDED) {
      current = t->link;
      continue;
    }
    s.current_id = t->id;
    int packet = NONE;
    if (t->state == STATE_SUSPENDED_RUNNABLE) {
      packet = t->queue;
      t->queue = s.packets[packet].link;
      t->state = t->queue == NONE ? STATE_RUNNING : STATE_RUNNABLE;
    }
    current = run_task(&s, t->id, packet);
  }
  return s.queue_count == 2322 && s.hold_count == 928;
}

int main(int argc, char **argv) {
  if (argc != 2) return 2;
  char *end = NULL;
  long outer = strtol(argv[1], &end, 10);
  if (!end || *end || outer < 0 || outer > 100000) return 2;
  for (long i = 0; i < outer; i++) if (!run_once()) return 1;
  if (outer) printf("Richards %ld\n", outer);
  return 0;
}
