#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <fcntl.h>
#include <time.h>
#include <sys/wait.h>
#include <sys/resource.h>
/* m N cmd...: min/median wall us, user+sys us, peak rss KB, exit status; stdout of child to /dev/null */
static int c(const void*a,const void*b){double x=*(double*)a,y=*(double*)b;return x<y?-1:x>y;}
int main(int ac,char**av){int n=atoi(av[1]);double*t=malloc(8*n);long rss=1<<30;int st=0;double cpu=1e18;
for(int i=0;i<n;i++){struct timespec a,b;struct rusage r;clock_gettime(CLOCK_MONOTONIC,&a);pid_t p=vfork();
 if(!p){int f=open("/dev/null",O_WRONLY);dup2(f,1);execv(av[2],av+2);_exit(127);}
 wait4(p,&st,0,&r);clock_gettime(CLOCK_MONOTONIC,&b);t[i]=(b.tv_sec-a.tv_sec)*1e6+(b.tv_nsec-a.tv_nsec)/1e3;
 if(r.ru_maxrss<rss)rss=r.ru_maxrss;double u=r.ru_utime.tv_sec*1e6+r.ru_utime.tv_usec+r.ru_stime.tv_sec*1e6+r.ru_stime.tv_usec;if(u<cpu)cpu=u;}
qsort(t,n,8,c);printf("min %10.0f us  med %10.0f us  cpu %10.0f us  rss %7ld KB  st %d\n",t[0],t[n/2],cpu,rss,st);}
