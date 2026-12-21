// => 200 undefined\nv 2\ninner 2\nouter 1\n105 function
print(early(2), typeof later); function early(x) { return x * 100; } var later = (x) => x + 1;
var v = 1; { var v = 2; } print("v", v);
let t = 1; { let t = 2; print("inner", t); } print("outer", t);
var obj = { base: 100, make: function () { return (n) => this.base + n; } }; print(obj.make()(5), typeof later);
