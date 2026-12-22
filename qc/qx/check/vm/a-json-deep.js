var N=200;let o={};for(let i=0;i<N;i++)o={a:o};let r;try{r=JSON.stringify(o).length===6*N+2}catch(e){r=e instanceof RangeError}print(r?"ok":"bad")
