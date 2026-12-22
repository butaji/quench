function f(n){try{return f(n+1)+1}catch(e){throw e}}try{f(0)}catch(e){print(e instanceof RangeError?"ok":"bad")}
