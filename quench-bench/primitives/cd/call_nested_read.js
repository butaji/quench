function alloc(n){return {n:n};}
const n = process.argv[2] ? 5 : 3;
let a = {n: n};
const v = {storage:a,last:n+1};
function add(v,elem){

return v.storage.n;

}
console.log(add(v,17));
