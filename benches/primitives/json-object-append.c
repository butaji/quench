/* C reference for benches/primitives/json-object-append.lua. */
#include <stdio.h>
#include <stdlib.h>
typedef struct { long n, last; long *v; } Vec;
typedef struct { Vec names, values; unsigned char hash[32]; } JsonObject;
static void append(Vec *x, long v) {
  if (!x->v) { x->n=10; x->last=1; x->v=calloc((size_t)x->n,sizeof(long)); }
  else if (x->last > x->n) { long n=x->n*2; long *p=calloc((size_t)n,sizeof(long)); for(long i=0;i<x->n;i++)p[i]=x->v[i];free(x->v);x->v=p;x->n=n; }
  x->v[x->last-1]=v; x->last++;
}
static void object_add(JsonObject *o, long keylen, long value) {
  append(&o->names,keylen); append(&o->values,value);
  long index=o->names.last-1;
  long slot=((keylen*1402589)&31);
  o->hash[slot]=(index<255)?(unsigned char)((index+1)&255):0;
}
int main(int argc,char **argv) {
  (void)argc; long rounds=atol(argv[1]), sum=0;
  for(long r=0;r<rounds;r++) {
    JsonObject o={0};
    for(long i=1;i<=200;i++) object_add(&o,(i%2==0)?1:2,i);
    for(long i=0;i<200;i++)sum+=o.names.v[i]+o.values.v[i];
    sum+=o.hash[(1402589&31)]+o.hash[(2*1402589&31)];
    free(o.names.v); free(o.values.v);
  }
  printf("%ld\n",sum);
}
