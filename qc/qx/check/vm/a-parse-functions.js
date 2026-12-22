var N=50;let n=N,s="";for(let i=0;i<n;i++)s+="function f(){";eval(s+"}".repeat(n));print("ok")
