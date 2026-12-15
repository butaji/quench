
function check(make) {
  var value = make();
  var generator = Object.getPrototypeOf(Object.getPrototypeOf(value));
  var asyncIterator = Object.getPrototypeOf(generator);
  print(typeof value[Symbol.iterator]);
  print(typeof value[Symbol.asyncIterator]);
  print(Object.getPrototypeOf(asyncIterator) === Object.prototype);
  print(Object.hasOwn(generator, Symbol.asyncIterator));
  print([typeof value.map, typeof value.take, typeof value[Symbol.dispose]].join(' '));
  print(value[Symbol.asyncIterator]() === value);
  print(Object.keys(Object.getOwnPropertyDescriptor(asyncIterator, Symbol.asyncIterator)).join(','));
}
check(function () { return (async function* () { yield 1; })(); });
check(function () { return new (Object.getPrototypeOf(async function* () {}).constructor)('yield 1')(); });
            
// expect: undefined
// expect: function
// expect: true
// expect: false
// expect: undefined undefined undefined
// expect: true
// expect: value,writable,enumerable,configurable
// expect: undefined
// expect: function
// expect: true
// expect: false
// expect: undefined undefined undefined
// expect: true
// expect: value,writable,enumerable,configurable
