(function () {
var {a,b:{c,d=5},...r}={a:1,b:{c:2},x:7,y:8}; console.log(a,c,d,r.x,r.y,r.a);
let [x,,y=3,...z]=[1,2,undefined,4,5]; console.log(x,y,z.join());
[x,y]=[y,x]; console.log(x,y);
var o={}; ({a:o.m,b:o["n"]}={a:10,b:20}); console.log(o.m,o.n);
function f({a,b=2},[c]){ return a+b+c; } console.log(f({a:1},[3]));
for (const [k,v] of [[1,2],[3,4]]) console.log(k,v);
for (let {q} of [{q:1},{q:2}]) console.log(q);
try { throw {code:4}; } catch ({code}) { console.log(code); }
const k="dyn"; const {[k]:w}={dyn:9}; console.log(w);
(function(){ let {a,b}={a:1,b:2}; { let [a]=[7]; console.log(a,b);} console.log(a); })();
})();
(function () {
var {...r}={x:7,y:8}; console.log(r.x,r.y);
var {a,...r}={a:1,x:7,y:8}; console.log(a,r.x,r.y,r.a);
var {a,...r}={x:7,a:1,y:8}; console.log(a,r.x,r.y,r.a);
})();
(function () {
let [x,,y=3,...z]=[1,2,undefined,4,5]; console.log(x,y,z.join());
})();
(function () {
(function(){let {a,b}={a:1,b:2};  console.log(a,b);})()
let {a,b}={a:1,b:2};  console.log(a,b);
})();
