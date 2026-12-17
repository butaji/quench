const n = process.argv[2] ? 5 : 3;
let v={storage:{},last:n};
function step(v){v.last=v.last+1;}
step(v);
step(v);
console.log(v.last);
