function f(a,b){return a+b}let n=0;for(let i=0;i<200000;i++)n+=typeof f(i&1?i:"x",i)==="number"?1:0;print(n===100000?"ok":n)
