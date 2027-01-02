(function () { function* g(){ return 1 }; console.log(g().next().value) })();
(function () { function* g(){ yield 1 }; console.log(g().next().value) })();
(function () { function* g(a){ yield a }; console.log(g(4).next().value) })();
(function () { function* g(a){ let x=yield a; console.log(x) }; let i=g(4); i.next(); console.log(i.next("h").value) })();
(function () { function* g(a,b=2){ yield a; yield b }; let i=g(4); i.next(); console.log(i.next("h").value) })();
(function () { function* g(){ try { yield 1 } finally { console.log("f") } }; let i=g(); i.next(); let r=i.return(7); console.log(r.value,r.done) })();
(function () { function* g(){ try { yield 1 } catch(e) { console.log("f",e) } }; let i=g(); i.next(); let r=i.throw(7); console.log(r.value,r.done) })();
(function () { function* g(){ yield* [1,2] }; for (const v of g()) console.log(v) })();
(function () { function* g(){ yield 3; yield 4 }; console.log([...g()].length) })();
(function () { function* g(){ yield 3; yield 4 }; let [a,b]=g(); console.log(a+b) })();
(function () { for (const v of (function*(){ for(let k=0;k<3;k++) yield k*k; })()) console.log(v) })();
(function () { function* g(){ for(let k=0;k<3;k++) yield k*k; } for(const v of g()) console.log(v) })();
(function () { function* g(){ for(let k=0;k<3;k++) yield k; } for(const v of g()) console.log(v) })();
(function () { function* g(){ let k=0; while(k<3) { yield k; k++ } } for(const v of g()) console.log(v) })();
(function () { function* g(){ var k=0; for(;k<3;) { yield k; k++ } } for(const v of g()) console.log(v) })();
(function () { function* g(){ var k=3; yield k*k } for(const v of g()) console.log(v) })();
(function () { function* g(){ var k=0; for(;k<1;) { yield k; k++ } } g().next(); console.log(1) })();
(function () { function* g(){ var k=0; for(;k<1;) { yield k; k++ } } let i=g(); i.next(); i.next(); console.log(1) })();
(function () { function* g(){ var k=0; for(;k<1;k++) { yield 5; } } let i=g(); i.next(); i.next(); console.log(1) })();
(function () { function* g(){ for(;;) { yield 5; } } let i=g(); i.next(); i.next(); console.log(1) })();
(function () { function* g(){ for(;;) { yield 5; return 1 } } let i=g(); i.next(); i.next(); console.log(1) })();
(function () { function* g(){ for(var k=0;k<2;k++) console.log(k); yield 2 } let i=g(); i.next(); i.next(); console.log(1) })();
(function () { for (const [i,v] of ["a","b"].entries()) console.log(i,v) })();
(function () { console.log([...[5,6].keys()].join(), [5,6].values().next().value, [][Symbol.iterator]===[].values) })();
(function () { function* g(){ yield* "ab"; } console.log([...g()].join()) })();
(function () { function* g(){ const r=yield* h(); console.log("r",r) } function* h(){ yield 1; return 5 } console.log([...g()].join()) })();
(function () { function* g(i){ yield i; yield i+1 } let s=0; for(let k=0;k<50;k++) for(const v of g(k)) s+=v; console.log(s) })();
(function () { function* g(i){ yield i; yield i+1 } let a=[]; for(let k=0;k<50;k++) a.push(g(k)); let s=0; for(const x of a) for(const v of x) s+=v; console.log(s) })();
(function () { function* g(){ yield 3; yield 4 }; console.log([...g()].length) })();
(function () { function* g(){ yield 3; yield 4 }; let a=[...g()]; console.log(a.length) })();
(function () { function* g(){ yield 3; yield 4 }; let a=[...g()]; console.log(a[1]) })();
(function () { function* g(){ yield 3; yield 4 }; let a=[...g(),5]; console.log(a.join()) })();
(function () { console.log([...[1,2].values()].length) })();
(function () { console.log([..."abc"].length) })();
(function () { const it={[Symbol.iterator](){ let i=0; return { next(){ return {value:i,done:i++>2} } } }}; console.log([...it].length) })();
(function () { function* g(){ yield 3 }; function f(){ return [...g()].length } console.log(f()) })();
(function () { function* g(){ yield 3 }; function f(){ return [...g()].length+1 } console.log(f()+1) })();
(function () { function* g(){ yield 3 }; let q=g(); console.log([...q].length) })();
(function () { function* g(){ yield 3 }; let q=g(); console.log([...[1]].length) })();
(function () { function* g(){ yield 3 }; g(); console.log([...[1]].length) })();
(function () { function* g(){ yield 3 }; console.log(0); console.log([...[1]].length) })();
(function () { function* g(){ yield 3 }; console.log([g()].length) })();
(function () { function* g(){ yield 3 }; function h(a){ return a.length } console.log(h([...g()])) })();
(function () { function* g(){ yield 3 }; console.log({...g()}.length) })();
(function () { function* g(){ yield 3 }; console.log(g().length) })();
(function () { function* g(){ yield 3 }; console.log([1].concat(g()).length) })();
(function () { function* g(){ yield 3 }; console.log([...[g()]].length) })();
(function () {
  function* g({yield: n}) {
    function ordinary(yield) { return yield; }
    (function yield() {});
    yield ordinary(n);
    yield { yield: 8 }.yield;
  }
  async function a({await: n}) {
    function ordinary(await) { return await; }
    (function await() {});
    console.log(ordinary(n), {await: 2}.await);
  }
  a({await: 1});
  console.log([...g({yield: 7})].join(","));
})();
function* plain(s) { for (let i = 0; i < s.length; i++) yield s[i]; }
for (const t of plain("ab")) console.log(t, typeof plain("")[Symbol.iterator]);
