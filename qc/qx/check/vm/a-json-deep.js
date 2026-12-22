let o={};for(let i=0;i<20000;i++)o={a:o};let r;try{r=JSON.stringify(o).length===120002}catch(e){r=e instanceof RangeError}print(r?"ok":"bad")
