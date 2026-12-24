// Small programs for the WebAssembly front end: memory, calls through a table, recursion, floats, growth, printing through WASI.
// clang --target=wasm32 -O2 -mbulk-memory -msign-ext -mnontrapping-fptoint -ffp-contract=off -fno-builtin-memset -fno-builtin-memmove -nostdlib -o programs.wasm programs.c
// programs.expected is what node:wasi prints for it.
typedef unsigned char u8; typedef unsigned u32; typedef unsigned long long u64;
void*memset(void*d,int v,unsigned long n){for(u8*p=d;n--;)*p++=v;return d;}
void*memmove(void*d,const void*s,unsigned long n){u8*a=d;const u8*b=s;if(a<b)while(n--)*a++=*b++;else while(n--)a[n]=b[n];return d;}
static u8 flags[20000]; static int arr[5000]; static double sinks[8];
static __attribute__((noinline)) int sieve(int n){int c=0;for(int i=2;i<n;i++)flags[i]=1;for(int i=2;i<n;i++)if(flags[i]){c++;for(int j=i+i;j<n;j+=i)flags[j]=0;}return c;}
static void qs(int*a,int l,int r){if(l>=r)return;int p=a[(l+r)/2],i=l,j=r;while(i<=j){while(a[i]<p)i++;while(a[j]>p)j--;if(i<=j){int t=a[i];a[i]=a[j];a[j]=t;i++;j--;}}qs(a,l,j);qs(a,i,r);}
static __attribute__((noinline)) u32 sort(int n){u32 s=12345;for(int i=0;i<n;i++){s=s*1103515245+12345;arr[i]=(int)s;}qs(arr,0,n-1);u32 h=0;for(int i=0;i<n;i++)h=h*31+arr[i];return h;}
static __attribute__((noinline)) int fib(int n){return n<2?n:fib(n-1)+fib(n-2);}
typedef struct{double x,y,z,vx,vy,vz,m;}B;
static B b[5]={{0,0,0,0,0,0,39.47},{4.84,-1.16,-.10,.6,2.8,-.02,.03},{8.34,4.12,-.4,-1.01,1.8,.008,.01},{12.89,-15.11,-.22,1.08,.86,-.01,.001},{15.37,-25.9,.179,.979,.594,-.034,.002}};
static __attribute__((noinline)) double nbody(int n){while(n--){for(int i=0;i<5;i++)for(int j=i+1;j<5;j++){double dx=b[i].x-b[j].x,dy=b[i].y-b[j].y,dz=b[i].z-b[j].z,d=dx*dx+dy*dy+dz*dz,m=.01/(d*__builtin_sqrt(d));b[i].vx-=dx*b[j].m*m;b[i].vy-=dy*b[j].m*m;b[i].vz-=dz*b[j].m*m;b[j].vx+=dx*b[i].m*m;b[j].vy+=dy*b[i].m*m;b[j].vz+=dz*b[i].m*m;}for(int i=0;i<5;i++){b[i].x+=.01*b[i].vx;b[i].y+=.01*b[i].vy;b[i].z+=.01*b[i].vz;}}double e=0;for(int i=0;i<5;i++)e+=b[i].x+b[i].vy*b[i].m;return e;}
typedef int(*F)(int,int);static int ad(int a,int b){return a+b;}static int su(int a,int b){return a-b;}static int mu(int a,int b){return a*b;}static int xo(int a,int b){return a^b;}
static F volatile fs[4]={ad,su,mu,xo};
static __attribute__((noinline)) int tab(int n){int s=1;for(int i=0;i<n;i++)s=fs[i&3](s,i);return s;}
static __attribute__((noinline)) int sw(int n){int s=0;for(int i=0;i<n;i++)switch(i%9){case 0:s+=3;break;case 1:s^=i;case 2:s-=7;break;case 3:s*=3;break;case 4:continue;case 5:if(s>100000)return s;s+=i;break;case 7:s=~s;break;default:s++;}return s;}
static __attribute__((noinline)) u64 mix(int n){u64 h=0xcbf29ce484222325ull;for(int i=0;i<n;i++){h^=(u8)i;h*=0x100000001b3ull;h=(h<<13)|(h>>51);h+=h/((u64)i+3);h^=h%1000003;}return h;}
static __attribute__((noinline)) int mandel(int n){int c=0;for(int y=0;y<n;y++)for(int x=0;x<n;x++){double cr=2.0*x/n-1.5,ci=2.0*y/n-1,r=0,i=0;int k=0;while(k<50&&r*r+i*i<4){double t=r*r-i*i+cr;i=2*r*i+ci;r=t;k++;}c+=k;}return c;}
static __attribute__((noinline)) float fl(int n){float s=0;for(int i=1;i<n;i++)s+=1.0f/(float)i*(i&1?1.f:-1.f);return s;}
static __attribute__((noinline)) int grow(int n){int o=__builtin_wasm_memory_grow(0,n);volatile u8*p=(u8*)(o*65536);p[n*65536-1]=7;p[0]=5;return __builtin_wasm_memory_size(0)*1000+p[0]+p[n*65536-1]+p[1];}
static __attribute__((noinline)) int mv(int n){for(int i=0;i<n;i++)flags[i]=i*7;__builtin_memmove(flags+3,flags,n-3);__builtin_memmove(flags,flags+11,n-11);__builtin_memset(flags+5,99,17);u32 h=0;for(int i=0;i<n;i++)h=h*33+flags[i];return h;}
typedef struct{const char*at;u32 size;}Piece;
__attribute__((import_module("wasi_snapshot_preview1"),import_name("fd_write"))) int fd_write(int fd,const Piece*pieces,int count,u32*written);
static void line(const char*name,long long value){
  char digits[24];int at=24;u64 left=value<0?-(u64)value:(u64)value;
  do digits[--at]='0'+left%10;while(left/=10);
  if(value<0)digits[--at]='-';
  u32 size=0,written;while(name[size])size++;
  Piece pieces[4]={{name,size},{" ",1},{digits+at,24-at},{"\n",1}};
  fd_write(1,pieces,4,&written);
}
void _start(void){
  line("sieve",sieve(9000));line("sort",sort(1500));line("fib",fib(17));line("nbody",(long long)(nbody(300)*1e12));line("table",tab(5000));line("switch",sw(5000));
  line("mix",mix(2000));line("mandel",mandel(40));line("float",(long long)(fl(5000)*1e9));line("grow",grow(3));line("move",mv(3000));
}
