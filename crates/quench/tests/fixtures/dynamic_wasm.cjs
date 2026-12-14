// (module (func (export "inc") (param i32) (result i32) local.get 0 i32.const 1 i32.add))
const moduleBytes = new Uint8Array([
  0, 97, 115, 109, 1, 0, 0, 0,
  1, 6, 1, 96, 1, 127, 1, 127,
  3, 2, 1, 0,
  7, 7, 1, 3, 105, 110, 99, 0, 0,
  10, 9, 1, 7, 0, 32, 0, 65, 1, 106, 11
]);
const {inc} = new WebAssembly.Instance(new WebAssembly.Module(moduleBytes)).exports;
const twice = Function("f", "x", "return f(f(x))");
console.log(twice(inc, 40), twice(inc, 2147483646));
