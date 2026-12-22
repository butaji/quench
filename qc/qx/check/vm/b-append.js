var N=500;let s="",x="x".repeat(4096);for(let i=0;i<N;i++)s+=x;print(s.length===4096*N?"ok":s.length)
