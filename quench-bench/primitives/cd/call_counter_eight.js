function alloc(n){let t={}; t.n=n; return t;}
const n = process.argv[2] ? 5 : 3;
let a = alloc(n);
let e={x:n+17};
const v = {storage:a,last:n+1};
function add(v,elem){
if (v.last > v.storage.n) {
v.storage=alloc(10)
}
v.last=v.last+1;
return;
}
add(v,e);
add(v,e);
add(v,e);
add(v,e);
add(v,e);
add(v,e);
add(v,e);
add(v,e);
console.log(v.last);
