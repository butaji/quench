// A symbol and a private name are themselves: the one that is kept and the one that is given back are the same.
const bad = [], same = (what, ok) => { if (!ok) bad.push(what); };
same('Symbol.for at once', Symbol.for('zz') === Symbol.for('zz'));
const first = Symbol.for('first'); same('Symbol.for later', first === Symbol.for('fir' + 'st')); same('its name', Symbol.keyFor(first) === 'first');
const many = Array.from({ length: 5000 }, (_, i) => Symbol.for('q' + i)); same('many', many.every((s, i) => s === Symbol.for('q' + i)));
const o = { [Symbol.for('key')]: 1 }; same('a key', o[Symbol.for('key')] === 1 && Object.getOwnPropertySymbols(o)[0] === Symbol.for('key'));
const own = Symbol('own'), box = Object(own); same('an own symbol', own === own.valueOf() && box.valueOf() === own && Symbol('own') !== own); same('no name', Symbol.keyFor(own) === undefined);
const make = () => class { #p = 1; static has(x) { return #p in x; } get p() { return this.#p; } }, A = make(), B = make(), a = new A(); same('a private name', A.has(a) && !B.has(a) && a.p === 1);
same('the known ones', Symbol.iterator === Symbol.iterator && [][Symbol.iterator] === Array.prototype.values);
if (bad.length) throw new Error('not the same: ' + bad.join(', '));
console.log('js identity ok');
