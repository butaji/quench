(function () {
var a=[1,2,3]; console.log([0,...a,4,...[5,6]].join(), Math.max(...a, 9), Math.max(...a));
function f(...r){return r.length+":"+r.join("-");} console.log(f(...a,...a), f(), f(1));
var o={p:1,q:2}; var z={...o,q:3,r:4}; console.log(z.p,z.q,z.r);
function C(x,y){this.s=x+y;} console.log(new C(...[3,4]).s);
console.log([..."héy"].length); var m={f(...x){return this===m && x.length}}; console.log(m.f(...a));
})();
