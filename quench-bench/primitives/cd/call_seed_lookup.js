function alloc(n){let t={}; t.n=n; return t;}
const n = process.argv[2] ? 5 : 3;
let a = alloc(10);
let first={x:n+17};
let second={x:n+19};
function add(v,elem){
if (v.storage === null) {v.storage=alloc(10);}
v.storage[v.last_idx]=elem;
v.last_idx=v.last_idx+1;
return;
}
const ops={add:add};
const v = {storage:a,first_idx:1,last_idx:1};
ops.add(v,first);
ops.add(v,second);
console.log(v.storage[1].x);
