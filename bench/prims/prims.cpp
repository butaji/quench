#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <string>
#include <unordered_map>
#include <vector>
template<class T> static inline void clobber(T*p){ asm volatile(""::"r"(p):"memory"); }
__attribute__((noinline)) static long f_call(long a,long b){ return a>b?a-b:b-a; }
__attribute__((noinline)) static long f_rec(long k){ if(k==0) return 0; long r=f_rec(k-1); asm(""::"r"(r)); return 1+r; }
__attribute__((noinline)) static void each(long m,const std::function<void(long)>&g){ for(long i=1;i<=m;i++) g(i); }
struct C{ long x=0; virtual C*add(long v)=0; }; struct D:C{ __attribute__((noinline)) C*add(long v) override { x+=v; return this; } };
struct P{ long x,y,z; }; struct F{ double x,y; }; struct E{ long v; E*next; };
static double p_count(long n){ long s=0; for(long i=1;i<=n;i++){ s+=i; asm(""::"r"(s)); } return s; }
static double p_branch(long n){ long s=0; for(long i=1;i<=n;i++){ if((i&3)==0) s+=i; else s-=1; asm(""::"r"(s)); } return s; }
static double p_mix(long n){ long x=74755; for(long i=1;i<=n;i++){ x=(x*1309+13849)&65535; asm(""::"r"(x)); } return x; }
static double p_divide(long n){ long s=0; for(long i=1;i<=n;i++) s+=(n/i)%7; return s; }
static double p_fill(long n){ static bool t[1000]; for(long r=0;r<n/1000;r++){ for(int i=0;i<1000;i++) t[i]=true; clobber(t); } return t[999]; }
static double p_new_fill(long n){ bool*t=0; for(long r=0;r<n/1000;r++){ delete[] t; t=new bool[1000]; for(int i=0;i<1000;i++) t[i]=true; clobber(t); } return t[999]*1000; }
static double p_scan(long n){ static bool t[1000]; for(int i=0;i<1000;i++) t[i]=(i+1)%3==0; long c=0; for(long r=0;r<n/1000;r++){ clobber(t); for(int i=0;i<1000;i++) if(t[i]) c++; } return c; }
static double p_mark(long n){ static bool t[1000]; for(long r=0;r<n/500;r++){ for(int k=1;k<1000;k+=2) t[k]=false; clobber(t); } return t[1]; }
static double p_sum_ints(long n){ static long t[1000]; for(int i=0;i<1000;i++) t[i]=i+1; long s=0; for(long r=0;r<n/1000;r++){ clobber(t); for(int i=0;i<1000;i++) s+=t[i]; } return s; }
static double p_sum_floats(long n){ static double t[1000]; for(int i=0;i<1000;i++) t[i]=i+1.5; double s=0; for(long r=0;r<n/1000;r++){ clobber(t); for(int i=0;i<1000;i++) s+=t[i]; } return s; }
static double p_swap(long n){ static long t[1000]; for(int i=0;i<1000;i++) t[i]=i+1; for(long r=0;r<n/999;r++){ for(int i=0;i<999;i++){ long a=t[i]; t[i]=t[i+1]; t[i+1]=a; } clobber(t); } return t[0]; }
static double p_call(long n){ long s=0; for(long i=1;i<=n;i++) s=f_call(s,i); return s; }
static double p_recurse(long n){ long s=0; for(long r=0;r<n/100;r++) s+=f_rec(100); return s; }
static double p_closure(long n){ long s=0; for(long r=0;r<n/100;r++) each(100,[&](long i){ s+=i; }); return s; }
static double p_method(long n){ C*o=new D(); for(long i=1;i<=n;i++) o->add(i); return o->x; }
static double p_field(long n){ P*o=new P{0,1,2}; clobber(o); for(long i=1;i<=n;i++){ o->x+=o->y; clobber(o); } return o->x; }
static double p_field_float(long n){ F*o=new F{0,1.5}; for(long i=1;i<=n;i++){ o->x+=o->y*0.5; clobber(o); } return o->x; }
static double p_new(long n){ P*o=new P{0,0,0}; for(long i=1;i<=n;i++){ P*q=new P{i,o->x,0}; clobber(q); delete o; o=q; } return o->x; }
static double p_walk(long n){ E*l=0; for(long i=1;i<=100;i++) l=new E{i,l}; long s=0; for(long r=0;r<n/100;r++){ clobber(l); for(E*e=l;e;e=e->next) s+=e->v; } return s; }
static double p_append(long n){ long c=0; for(long r=0;r<n/1000;r++){ std::vector<long> t; for(long i=1;i<=1000;i++) t.push_back(i); clobber(t.data()); c+=t.size(); } return c; }
static double p_bytes(long n){ std::string a; for(int i=0;i<100;i++) a+="abcdefghij"; long s=0; for(long r=0;r<n/1000;r++){ clobber(a.data()); for(size_t i=0;i<a.size();i++) s+=(unsigned char)a[i]; } return s; }
static double p_key(long n){ std::unordered_map<std::string,long> t; std::vector<std::string> ks; for(int i=1;i<=100;i++){ ks.push_back("k"+std::to_string(i)); t[ks.back()]=i; } long s=0; for(long r=0;r<n/100;r++) for(auto&k:ks) s+=t[k]; return s; }
int main(int c,char**v){ long n=atol(v[2]);
  if(!strcmp(v[1],"count")) printf("%.14g\n",p_count(n));
  if(!strcmp(v[1],"branch")) printf("%.14g\n",p_branch(n));
  if(!strcmp(v[1],"mix")) printf("%.14g\n",p_mix(n));
  if(!strcmp(v[1],"divide")) printf("%.14g\n",p_divide(n));
  if(!strcmp(v[1],"fill")) printf("%.14g\n",p_fill(n));
  if(!strcmp(v[1],"new-fill")) printf("%.14g\n",p_new_fill(n));
  if(!strcmp(v[1],"scan")) printf("%.14g\n",p_scan(n));
  if(!strcmp(v[1],"mark")) printf("%.14g\n",p_mark(n));
  if(!strcmp(v[1],"sum-ints")) printf("%.14g\n",p_sum_ints(n));
  if(!strcmp(v[1],"sum-floats")) printf("%.14g\n",p_sum_floats(n));
  if(!strcmp(v[1],"swap")) printf("%.14g\n",p_swap(n));
  if(!strcmp(v[1],"call")) printf("%.14g\n",p_call(n));
  if(!strcmp(v[1],"recurse")) printf("%.14g\n",p_recurse(n));
  if(!strcmp(v[1],"closure")) printf("%.14g\n",p_closure(n));
  if(!strcmp(v[1],"method")) printf("%.14g\n",p_method(n));
  if(!strcmp(v[1],"field")) printf("%.14g\n",p_field(n));
  if(!strcmp(v[1],"field-float")) printf("%.14g\n",p_field_float(n));
  if(!strcmp(v[1],"new")) printf("%.14g\n",p_new(n));
  if(!strcmp(v[1],"walk")) printf("%.14g\n",p_walk(n));
  if(!strcmp(v[1],"append")) printf("%.14g\n",p_append(n));
  if(!strcmp(v[1],"bytes")) printf("%.14g\n",p_bytes(n));
  if(!strcmp(v[1],"key")) printf("%.14g\n",p_key(n));
}
