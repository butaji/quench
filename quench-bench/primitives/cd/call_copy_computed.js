function alloc(n){return {n:n};}
const n = process.argv[2] ? 5 : 3;
let a = {n: n};
const v = {storage:a,last:n+1};
function add(v,elem){
if (v.storage === null) { v.storage = alloc(10); } else if (v.last > v.storage.n) {
let b = alloc(2 * v.storage.n);
for(let i=1;i<=v.storage.n;i++){b[i]=v.storage[i];}
v.storage = b;
}
v.storage[v.last]=elem;
v.last=v.last+1;
return;
}
add(v,n+17);
console.log(v.storage[v.last-1]);
