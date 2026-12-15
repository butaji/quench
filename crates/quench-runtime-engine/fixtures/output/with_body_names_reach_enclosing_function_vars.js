// forms: Specialized
function f(o) { var x = 42; function inner(o) { with (o) { return x; } } return inner(o); } print(f({})); print(f({ x: 7 }));
// expect: 42
// expect: 7
