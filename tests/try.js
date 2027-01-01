function f(n) {
  let k=1;
  try {
    k+=n;
    if (n===3) throw k;
    if (n===2) return 42;
    if (n===1) return;
  } catch (e) {
    return e + k;
  }
  return k;
}
console.log(f(0), f(1), f(2), f(3), f(4));
function nested(n) {
  try { try { throw n; } catch(e) { throw e+1; } } catch(e) { return e+2; }
}
console.log(nested(7));
function read(n) {
  try {
    if (n % 2) throw n;
    return n;
  } catch (e) { return e + 1; }
}
let sum = 0;
for (let i=0; i<25000; i++) sum += read(i);
console.log(sum);
function nothing(){}
function end(){try {return nothing();} catch(e){return e;} return 7;}
console.log(end());
function get(){try {return this.x;} catch(e){return 0;}}
let obj={x:33, get:get};
console.log(obj.get());
try {console.log("ok");}catch(e){console.log("fail");}
let e = "outer";
let readError;
try { throw "inner"; } catch (e) { readError = function(){ return e; }; }
console.log(readError(), e);
try {throw false;} catch {console.log("caught");}
function cleanup(n) {
  try {
    if (n === 1) return 10;
    if (n > 1) throw n;
  } catch (e) {
    if (e === 2) return e + 20;
    throw e + 30;
  } finally {
    let x = n + 1;
    console.log("cleanup", x);
    if (n === 4) return 44;
  }
  return 0;
}
for (let j=0;j<5;j++) {
  try {console.log(cleanup(j));} catch (e) {console.log("caught", e);}
}
function wind(n) {
  try { if (n) throw false; return; }
  finally { console.log("after", n); }
  return 7;
}
try { console.log(wind(0)); wind(1); } catch (e) {console.log(e);}
// An absent binding differs from one that contains undefined.
console.log(typeof missing, typeof (missing), undefined);
try { missing; } catch (e) {
  console.log(e.name, e.message, e.constructor === ReferenceError,
              e instanceof ReferenceError, e instanceof Error);
}
try { typeof missing.value; } catch (e) { console.log(e.name); }
function readEmpty() { return empty; }
var empty;
console.log(readEmpty());
// Who calls a function through a protected block has set no field before.
var late = {a: 1};
function guarded(f) { var r; try { r = f(); } catch (e) { r = "ERR"; } console.log(r); }
guarded(function () { return 5; });
guarded(function () { late.c++; return late.c; });
