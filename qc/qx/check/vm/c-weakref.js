var N=75;let a=[],x="x";for(let i=0;i<20;i++)x+=x;(async()=>{for(let i=0;i<N;i++){a[i]=new WeakRef({s:x+i});await 0}print("ok")})()
