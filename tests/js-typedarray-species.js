const a = new Int8Array([1, 2, 3]);
let calls = 0;
a.constructor = { get [Symbol.species]() { if (calls !== 3) throw new Error('species order'); return Uint16Array; } };
const selected = a.filter(v => { calls++; return v > 1; });
const b = new Uint8Array([4, 5]);
b.constructor = undefined;
const fallback = b.filter(v => v > 4);
const c = new Int8Array([1]);
c.constructor = null;
let nullRejected = false;
try { c.filter(() => true); } catch (e) { nullRejected = e instanceof TypeError; }
const mapped = new Int16Array([2, 3]).map(v => v * 2);
let ctorLength = -1;
const checked = new Uint8Array([7, 8]).filter(v => v > 7);
checked.constructor = class extends Uint8Array { constructor(n) { ctorLength = n; super(n); } };
const lengthChecked = checked.map(v => v);
const big = new BigInt64Array([1n]);
big.constructor = { [Symbol.species]: Int8Array };
let contentTypeRejected = false;
try { big.filter(() => false); } catch (e) { contentTypeRejected = e instanceof TypeError; }
const badResultSource = new Uint8Array([1]);
badResultSource.constructor = { [Symbol.species]: class { constructor() { return {}; } } };
let badResultRejected = false;
try { badResultSource.filter(() => false); } catch (e) { badResultRejected = e instanceof TypeError; }
const shortSource = new Uint8Array([1, 2]);
shortSource.constructor = { [Symbol.species]: class extends Uint8Array { constructor() { super(0); } } };
let shortRejected = false;
try { shortSource.filter(() => true); } catch (e) { shortRejected = e instanceof TypeError; }
const throwingSource = new Uint8Array([1]);
throwingSource.constructor = { [Symbol.species]: class { constructor() { throw new RangeError('species ctor'); } } };
let constructorErrorPropagated = false;
try { throwingSource.filter(() => false); } catch (e) { constructorErrorPropagated = e instanceof RangeError; }
let order = '';
const orderSource = new Uint8Array([1]);
orderSource.constructor = { get [Symbol.species]() { order += 's'; return Uint8Array; } };
orderSource.map(v => { order += 'c'; return v; });
const sliceSource = new Uint8Array([1, 2, 3, 4]);
sliceSource.constructor = class extends Uint16Array {};
const sliced = sliceSource.slice(1, 3);
const sharedSource = new Uint8Array([5, 6, 7, 8]);
let subArgs = '';
sharedSource.constructor = class extends Uint8Array {
  constructor(buffer, offset, length) { subArgs = `${offset}:${length}`; super(buffer, offset, length); }
};
const shared = sharedSource.subarray(1, 3);
const subShared = shared.buffer === sharedSource.buffer && shared.byteOffset === 1;
console.log(selected instanceof Uint16Array, calls, selected.length, selected[0], selected[1], fallback instanceof Uint8Array, fallback[0], nullRejected, mapped[0], mapped[1], lengthChecked instanceof Uint8Array, ctorLength, contentTypeRejected, badResultRejected, shortRejected, constructorErrorPropagated, order, sliced instanceof Uint16Array, sliced[0], sliced[1], subShared, subArgs);
