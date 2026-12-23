var N=2000, a=[], n=0;
for(let i=0;i<N;i++){var o={};Object.defineProperty(o,'k',{get:function(){return i}});a.push(o)}
for(var i=0;i<N;i++)n+=a[i].k;
print(n===N*(N-1)/2?"ok":"bad")
