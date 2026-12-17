const vm = require('node:vm');
function describe([ArrayBuffer, SharedArrayBuffer, Uint8Array]) {
    const keys = Object.getOwnPropertyNames;
    for (const C of [ArrayBuffer, SharedArrayBuffer]) {
        // Compare the common API even on engines with immutable buffers.
        const common = keys(C.prototype).filter(k => !/immutable/i.test(k));
        console.log(JSON.stringify([keys(C), common]));
    }
    return Object.getPrototypeOf(Uint8Array.prototype);
}
const main = describe([ArrayBuffer, SharedArrayBuffer, Uint8Array]);
const other = describe(vm.runInNewContext('[ArrayBuffer, SharedArrayBuffer, Uint8Array]'));
const view = new Uint8Array(7);
for (const key of ['length', 'byteLength', 'byteOffset', 'buffer']) {
    const local = Object.getOwnPropertyDescriptor(main, key);
    const remote = Object.getOwnPropertyDescriptor(other, key);
    console.log(remote.get !== local.get, remote.get.call(view) === view[key],
                remote.configurable, remote.enumerable, delete other[key],
                key in other, local.get === Object.getOwnPropertyDescriptor(main, key).get);
}
console.log(other.values === other[Symbol.iterator], view.length);
