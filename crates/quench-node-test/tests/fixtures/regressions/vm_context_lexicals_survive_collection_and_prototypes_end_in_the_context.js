const vm = require('vm');
const context = vm.createContext({});
let source = 'let kept = [';
for (let i = 0; i < 50; i++) source += `{"id":${i},"params":{"a":[1,"x${i}",{"b":${i}}]}},`;
source += '{"z":1}];';
vm.runInContext(source, context);
console.log(vm.runInContext(`
  let total = 0;
  for (let round = 0; round < 20; round++) {
    const garbage = [];
    for (let i = 0; i < 100000; i++) garbage.push({ i });
    total += JSON.stringify(kept).length;
  }
  total`, context));
// Every chain in the context ends at its own %Object.prototype%.
console.log(vm.runInContext('Object.getPrototypeOf(Object.prototype) === null', context));
