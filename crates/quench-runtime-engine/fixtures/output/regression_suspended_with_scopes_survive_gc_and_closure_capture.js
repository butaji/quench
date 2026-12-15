
var x="outer",saved;function* f(){with({x:"inner"}){saved=()=>x;try{yield x;yield eval("x");}finally{$262.gc();print(saved());print(x);}}}var g=f();print(g.next().value);$262.gc();print(g.next().value);$262.gc();print(g.return("done").value);print(saved());print(x);
var x="outer";async function asyncRun(){with({x:"inner"}){await 0;$262.gc();print(x);await 0;print(eval("x"));}}asyncRun();$262.gc();print(x);
            
// expect: inner
// expect: inner
// expect: inner
// expect: inner
// expect: done
// expect: inner
// expect: outer
// expect: outer
// expect: inner
// expect: inner
