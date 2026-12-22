var N=5000;function* g(){yield 1}let n=0;for(let i=0;i<N;i++)n+=g().next().value;print(n===N?"ok":n)
