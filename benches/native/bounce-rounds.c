// 8 balls at once in 32-bit lanes, all 50 rounds in registers; objects are filled first, then read and written back, as Lua needs
#include <immintrin.h>
#include <stdio.h>
#include <stdlib.h>
typedef struct{long h,l,m,x,y,xv,yv;}B;
static B*balls[100];static B mem[100];
#define R (seed=(seed*1309+13849)&65535)
__attribute__((noinline)) int bench(void){long seed=74755;int bounces=0;
 for(int i=0;i<100;i++){B*b=&mem[i];b->h=1;b->l=0;b->m=0;b->x=R%500;b->y=R%500;b->xv=R%300-150;b->yv=R%300-150;balls[i]=b;}
 __m256i lim=_mm256_set1_epi32(500),z=_mm256_setzero_si256();
 int i=0;
 for(;i<100;i+=8){int m=100-i<8?100-i:8;int a[4][8]={{0}};
  for(int k=0;k<m;k++){B*b=balls[i+k];a[0][k]=b->x;a[1][k]=b->y;a[2][k]=b->xv;a[3][k]=b->yv;}
  __m256i x=_mm256_loadu_si256((void*)a[0]),y=_mm256_loadu_si256((void*)a[1]),u=_mm256_loadu_si256((void*)a[2]),v=_mm256_loadu_si256((void*)a[3]),c=z;
  for(int r=0;r<50;r++){
   x=_mm256_add_epi32(x,u);y=_mm256_add_epi32(y,v);
   __m256i xh=_mm256_cmpgt_epi32(x,lim),yh=_mm256_cmpgt_epi32(y,lim),xc=_mm256_max_epi32(_mm256_min_epi32(x,lim),z),yc=_mm256_max_epi32(_mm256_min_epi32(y,lim),z);
   __m256i xb=_mm256_xor_si256(_mm256_cmpeq_epi32(x,xc),_mm256_set1_epi32(-1)),yb=_mm256_xor_si256(_mm256_cmpeq_epi32(y,yc),_mm256_set1_epi32(-1));
   __m256i ua=_mm256_abs_epi32(u),va=_mm256_abs_epi32(v);
   ua=_mm256_sub_epi32(_mm256_xor_si256(ua,xh),xh);va=_mm256_sub_epi32(_mm256_xor_si256(va,yh),yh);
   u=_mm256_blendv_epi8(u,ua,xb);v=_mm256_blendv_epi8(v,va,yb);
   x=xc;y=yc;c=_mm256_sub_epi32(c,_mm256_or_si256(xb,yb));}
  int q[8];_mm256_storeu_si256((void*)a[0],x);_mm256_storeu_si256((void*)a[1],y);_mm256_storeu_si256((void*)a[2],u);_mm256_storeu_si256((void*)a[3],v);_mm256_storeu_si256((void*)q,c);
  for(int k=0;k<m;k++){B*b=balls[i+k];b->x=a[0][k];b->y=a[1][k];b->xv=a[2][k];b->yv=a[3][k];bounces+=q[k];}}
 return bounces;}
int main(int c,char**v){int n=atoi(v[2]);int ok=1;for(int i=0;i<n;i++){asm volatile(""::: "memory");ok&=bench()==1331;}printf("%d\n",ok);return 0;}
