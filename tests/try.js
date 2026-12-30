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
