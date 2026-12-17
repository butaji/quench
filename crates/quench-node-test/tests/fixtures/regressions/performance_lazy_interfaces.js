// Inspect before requiring perf_hooks, then check the cached bindings.
const names = [
  'Performance', 'PerformanceEntry', 'PerformanceMark', 'PerformanceMeasure',
  'PerformanceObserver', 'PerformanceObserverEntryList', 'PerformanceResourceTiming',
];
const original = Object.getOwnPropertyDescriptor(globalThis, 'performance');
console.log(typeof original.get, typeof original.set, original.enumerable, original.configurable);
const replacement = {};
globalThis.PerformanceMark = replacement;
delete globalThis.PerformanceMeasure;
const descriptors = names.map(name => Object.getOwnPropertyDescriptor(globalThis, name));
const hooks = require('perf_hooks');
for (let i = 0; i < names.length; i++) {
  const name = names[i];
  const d = descriptors[i];
  if (!d) {
    console.log(name, name in globalThis);
    continue;
  }
  const expected = name === 'PerformanceMark' ? replacement : hooks[name];
  console.log(name, 'value' in d, d.writable, d.enumerable, d.configurable,
    d.value === expected, globalThis[name] === expected);
}
console.log(globalThis.performance === hooks.performance);
globalThis.performance = replacement;
console.log(globalThis.performance === replacement,
  Object.getOwnPropertyDescriptor(globalThis, 'performance').get === original.get);
