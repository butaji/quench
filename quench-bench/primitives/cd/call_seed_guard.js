function alloc(n){let t={}; t.n=n; return t;}
const n = process.argv[2] ? 5 : 3;
let a = alloc(10);
let first={x:n+17};
let second={x:n+19};
const v = {storage:a,last:n+1};
function add(v,elem){
if (v.storage === null) {v.storage=alloc(10);}
v.storage[v.last]=elem;
v.last=v.last+1;
return;
}
add(v,first);
add(v,second);
console.log(v.storage[n+1].x);
