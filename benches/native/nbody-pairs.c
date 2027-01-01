// all 10 pairs worked out at once: distances first, 4 roots and divides at a time; same results to the bit as one after another
#include <immintrin.h>
#include <stdio.h>
#include <stdlib.h>
#include <math.h>
typedef struct{long h;double x,y,z,w,vx,vy,vz,vw,m;}B;
#define PI 3.141592653589793
#define S (4*PI*PI)
#define D 365.24
static B b[5]={{0,0,0,0,0,0,0,0,0,S},
{0,4.84143144246472090e+00,-1.16032004402742839e+00,-1.03622044471123109e-01,0,1.66007664274403694e-03*D,7.69901118419740425e-03*D,-6.90460016972063023e-05*D,0,9.54791938424326609e-04*S},
{0,8.34336671824457987e+00,4.12479856412430479e+00,-4.03523417114321381e-01,0,-2.76742510726411e-03*D,4.99852801234917238e-03*D,2.30417297573763929e-05*D,0,2.85885980666130812e-04*S},
{0,1.28943695621391310e+01,-1.51111514016986312e+01,-2.23307578892655734e-01,0,2.96460137564761618e-03*D,2.37847173959480950e-03*D,-2.96589568540237556e-05*D,0,4.36624404335156298e-05*S},
{0,1.53796971148509165e+01,-2.59193146099879641e+01,1.79258772950371181e-01,0,2.68067772490389322e-03*D,1.62824170038242295e-03*D,-9.51592254519715870e-05*D,0,5.15138902046611451e-05*S}};
static __m256d four(__m256d a,__m256d c,__m256d d,__m256d e){a=_mm256_mul_pd(a,a);c=_mm256_mul_pd(c,c);d=_mm256_mul_pd(d,d);e=_mm256_mul_pd(e,e);
 __m256d l=_mm256_hadd_pd(a,c),h=_mm256_hadd_pd(d,e); /* x2+y2, z2+0 per pair */
 return _mm256_add_pd(_mm256_permute2f128_pd(l,h,0x20),_mm256_permute2f128_pd(l,h,0x31));}
__attribute__((noinline)) static void adv(long n,double dt){
 __m256d p[5],v[5],m[5],DT=_mm256_set1_pd(dt);for(int i=0;i<5;i++){p[i]=_mm256_loadu_pd(&b[i].x);v[i]=_mm256_loadu_pd(&b[i].vx);m[i]=_mm256_set1_pd(b[i].m);}
 while(n--){__m256d d[10];
#define P(k,i,j) d[k]=_mm256_sub_pd(p[i],p[j]);
  P(0,0,1)P(1,0,2)P(2,0,3)P(3,0,4)P(4,1,2)P(5,1,3)P(6,1,4)P(7,2,3)P(8,2,4)P(9,3,4)
  __m256d g[3];g[0]=four(d[0],d[1],d[2],d[3]);g[1]=four(d[4],d[5],d[6],d[7]);g[2]=four(d[8],d[9],d[8],d[9]);
  double w[12];for(int k=0;k<3;k++)_mm256_storeu_pd(w+4*k,_mm256_div_pd(DT,_mm256_mul_pd(g[k],_mm256_sqrt_pd(g[k]))));
#define V(k,i,j) {__m256d q=_mm256_broadcast_sd(w+k);v[i]=_mm256_sub_pd(v[i],_mm256_mul_pd(_mm256_mul_pd(d[k],m[j]),q));v[j]=_mm256_add_pd(v[j],_mm256_mul_pd(_mm256_mul_pd(d[k],m[i]),q));}
  V(0,0,1)V(1,0,2)V(2,0,3)V(3,0,4)V(4,1,2)V(5,1,3)V(6,1,4)V(7,2,3)V(8,2,4)V(9,3,4)
  for(int i=0;i<5;i++)p[i]=_mm256_add_pd(p[i],_mm256_mul_pd(DT,v[i]));}
 for(int i=0;i<5;i++){_mm256_storeu_pd(&b[i].x,p[i]);_mm256_storeu_pd(&b[i].vx,v[i]);}}
static double en(void){double e=0;for(int i=0;i<5;i++){e+=.5*b[i].m*(b[i].vx*b[i].vx+b[i].vy*b[i].vy+b[i].vz*b[i].vz);for(int j=i+1;j<5;j++){double x=b[i].x-b[j].x,y=b[i].y-b[j].y,z=b[i].z-b[j].z;e-=b[i].m*b[j].m/sqrt(x*x+y*y+z*z);}}return e;}
int main(int c,char**v){double x=0,y=0,z=0;for(int i=0;i<5;i++){x+=b[i].vx*b[i].m;y+=b[i].vy*b[i].m;z+=b[i].vz*b[i].m;}b[0].vx=-x/S;b[0].vy=-y/S;b[0].vz=-z/S;adv(atol(v[2]),0.01);printf("%.17g\n",en());}
