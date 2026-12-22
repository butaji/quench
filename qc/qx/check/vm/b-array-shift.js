var N=300;let a=[],n=0;for(let i=0;i<N;i++)a.push(i);while(a.length)n+=a.shift();print(n===N*(N-1)/2?"ok":n)
