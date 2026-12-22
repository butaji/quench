var N=100;let n=N,s="(".repeat(n)+"1"+")".repeat(n),r;try{r=eval(s)===1}catch(e){r=true}print(r?"ok":"bad")
