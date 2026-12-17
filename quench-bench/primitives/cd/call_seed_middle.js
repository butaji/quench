function alloc(n){let t={}; t.n=n; return t;}
const n = process.argv[2] ? 5 : 3;

let c={x:n+21};let second={x:n+19};let first={x:n+17};
function add(v,elem){
if (v.storage === null) {v.storage=alloc(10);} else if(v.last_idx>v.storage.n){let a=alloc(2*v.storage.n);for(let i=1;i<=v.storage.n;i++){a[i]=v.storage[i]}v.storage=a;}
v.storage[v.last_idx]=elem;
v.last_idx=v.last_idx+1;
return;
}
function at(v,i){if(v.storage===null)return null;if(i>v.storage.n)return null;return v.storage[i];}
const ops={add:add,at:at};
function owner(){return Object.setPrototypeOf({storage:alloc(3),first_idx:1,last_idx:1},ops);} const v=owner();
ops.add(v,first);ops.add(v,second); ops.add(v,c);
console.log(v.storage[2].x);
