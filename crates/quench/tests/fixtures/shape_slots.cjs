'use strict';
const symbol = Symbol('slot');
function build() {
  const object = {};
  for (let i = 0; i < 300; i++) {
    object['k' + i] = i;
    if (i % 7 === 0) Object.defineProperty(object, 'k' + i, { enumerable: false });
    if (i % 11 === 0) Object.keys(object);
  }
  object[symbol] = 123;
  return object;
}
function snapshot(object, keys = Reflect.ownKeys(object)) {
  return keys.map(key => {
    const d = Object.getOwnPropertyDescriptor(object, key);
    return [String(key), d.value, d.writable, d.enumerable, d.configurable,
      typeof d.get, typeof d.set, object[key]];
  });
}
const a = build(), b = build();
for (const object of [a, b]) {
  for (const index of [0, 63, 64, 127, 128, 255, 299]) {
    const key = 'k' + index;
    Object.defineProperty(object, key, { enumerable: true });
    Object.defineProperty(object, key, { get() { return index + 1000; }, configurable: true });
    Object.keys(object);
    Object.defineProperty(object, key, { value: index + 2000, writable: true });
  }
  let stored = 0;
  Object.defineProperty(object, 'k128', {
    get() { return stored; }, set(value) { stored = value; }, configurable: true
  });
  Object.defineProperty(object, 'k127', {
    set(value) { stored = value * 2; }, configurable: true
  });
  object.k128 = 12;
  object.k127 = 23;
  delete object.k65;
  object.k65 = 're-added';
  Object.defineProperty(object, symbol, { writable: false, enumerable: false });
}
gc();
console.log(JSON.stringify([snapshot(a), snapshot(b)]));
Object.freeze(a);
let error;
try { a.k64 = 0; } catch (e) { error = e.name; }
console.log(JSON.stringify([error, Object.isFrozen(a), snapshot(a)]));

const getters = {};
for (let i = 0; i < 70; i++) {
  Object.defineProperty(getters, 'g' + i, {
    get() { return i; }, enumerable: true, configurable: true
  });
}
Object.defineProperty(getters, 'g32', { set(value) {}, configurable: true });
Object.defineProperty(getters, 'g64', { value: 'changed', writable: false });
gc();
console.log(JSON.stringify(snapshot(getters)));

// Re-export an imported callback through a Wasm (i32) -> i32 signature.
const moduleBytes = new Uint8Array([
  0,97,115,109,1,0,0,0,1,6,1,96,1,127,1,127,
  2,7,1,1,109,1,102,0,0,7,5,1,1,102,0,0
]);
const wasm = new WebAssembly.Module(moduleBytes);
const { f } = new WebAssembly.Instance(wasm, { m: { f(x) { return x + 1; } } }).exports;
const { resolve, reject } = Promise.withResolvers();
const callbacks = [f, queueMicrotask, resolve, reject, Proxy.revocable({}, {}).revoke, x => x];
function callbackInfo(fn) {
  return snapshot(fn, Reflect.ownKeys(fn).filter(key => key === 'name' || key === 'length'));
}
console.log(JSON.stringify(callbacks.map(callbackInfo)));
delete f.length;
Object.defineProperty(resolve, 'name', { value: 'settle' });
gc();
console.log(f(41), JSON.stringify(callbacks.map(callbackInfo)));

const builtins = [Array.prototype.values, String.prototype.trimStart, Number.parseInt, Math.abs];
console.log(JSON.stringify(builtins.map(callbackInfo)),
  builtins[0] === Array.prototype[Symbol.iterator],
  builtins[1] === String.prototype.trimLeft,
  builtins[2] === parseInt);
const other = require('node:vm').runInNewContext('[Array.prototype.push, Object.keys]');
console.log(JSON.stringify(other.map(callbackInfo)), other[0] === Array.prototype.push);
Object.defineProperty(other[0], 'name', { value: 'append' });
gc();
console.log(other[0].name, Array.prototype.push.name, other[0].call([], 1));
