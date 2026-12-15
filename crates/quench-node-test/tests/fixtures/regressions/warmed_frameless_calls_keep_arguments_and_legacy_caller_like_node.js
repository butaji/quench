function outer(r) {
  function f() {
    var x = Array(arguments.length);
    for (var g = 0; g < x.length; g++) x[g] = arguments[g];
    function b() { r.apply(null, x); }
    b();
  }
  return function m() { f(null, 'body'); };
}
function peek() { return peek.caller ? Array.from(peek.caller.arguments).join(',') : 'none'; }
function host(a, b) { a = 9; return peek(); }
for (let k = 0; k < 6; k++) {
  outer(function (e, v) { console.log(k, e, v); })();
  console.log(host(1, 2));
}
