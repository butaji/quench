#include <stdio.h>
#include <stdlib.h>
#include <math.h>
typedef struct { double x,y,z; } Vec;
typedef struct { int plane; Vec p; double r,d; } Shape;
static double dot(Vec a, Vec b) { return a.x*b.x+a.y*b.y+a.z*b.z; }
static double intersect(Shape s, Vec o, Vec d) {
  if (s.plane) {
    double vd=dot(s.p,d);
    if (vd==0) return -1;
    double t=-(dot(s.p,o)+s.d)/vd;
    return t>0 ? t : -1;
  }
  Vec q={o.x-s.p.x,o.y-s.p.y,o.z-s.p.z};
  double b=dot(q,d), c=dot(q,q)-s.r*s.r, disc=b*b-c;
  return disc>0 ? -b-sqrt(disc) : -1;
}
int main(int count, char **args) {
  double normalLength=sqrt(1.07);
  Shape s[3]={{1,{0.1/normalLength,0.9/normalLength,-0.5/normalLength},0,1.2},{0,{-1.5,1.5,2},1.5,0},{0,{1,0.25,1},0.5,0}};
  long rounds=atol(args[1]); double total=0;
  for(long k=0;k<rounds;k++) {
    Vec d={(k*37%101)/50.5-1,(k*53%103)/51.5-1,5};
    double m=sqrt(dot(d,d)); d=(Vec){d.x/m,d.y/m,d.z/m};
    Vec o={0,0,-15}; double best=2000; int hits=0, bestIndex=-1;
    for(int i=0;i<3;i++) { double h=intersect(s[i],o,d); if(h>=0 && h<best) {best=h; bestIndex=i; hits++;} }
    total+=(best<2000?best:0)*100+hits+(bestIndex+1)*0.25;
  }
  printf("%.0f\n",floor(total));
}
