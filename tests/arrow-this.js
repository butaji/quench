(function () {
const add = (a, b) => a + b; const sq = x => x * x; const f0 = () => { return 7; };
console.log(add(2,3), sq(5), f0(), (() => ({a:1}).a)());
function T(){ this.v = 3; this.g = () => this.v; this.h = () => arguments.length; }
var t = new T(1,2); console.log(t.g(), t.h());
console.log([3,1,2].sort((a,b)=>a-b).join());
const curry = a => b => c => a+b+c; console.log(curry(1)(2)(3));
function d(a, b=a+1, {c, e=9}={c:4}, ...r){ return a+","+b+","+c+","+e+","+r.length; }
console.log(d(1)); console.log(d(1,2,{c:3,e:5},7,8,9));
const g = (a, [b, c=8]=[1]) => a*b*c; console.log(g(2), g(2,[3,4]));
})();
