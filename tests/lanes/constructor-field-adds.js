// Constructors that add many fields to `this`: the receivers a constructor's learned storage
// reserves and the adds its steady sites make stay exact while the prototype chain changes under
// them (setters, read-only and frozen prototypes), across `Reflect.construct`, subclasses, early
// returns, non-extensible receivers and collections that move the slack of reserved runs.
'use strict';
class Version {
  constructor(raw, k) {
    if (raw instanceof Version) return raw;
    this.options = { k };
    this.loose = (k & 1) === 0;
    this.includePrerelease = (k & 2) === 0;
    this.raw = raw;
    this.major = k % 4;
    this.minor = (k * 7) % 13;
    this.patch = (k * 11) % 17;
    this.prerelease = k % 9 === 0 ? ['beta', k] : [];
    this.build = [];
    this.format();
  }
  format() {
    this.version = `${this.major}.${this.minor}.${this.patch}`;
    return this.version;
  }
}
function Point(x, y, z) {
  this.x = x;
  this.y = y;
  if (z !== undefined) this.z = z;
  this.sum = x + y + (z || 0);
}
class Tagged extends Version {
  constructor(raw, k) {
    super(raw, k);
    this.tag = 't' + k;
    this.extra = k * 2;
  }
}
const kept = [];
let digest = 0;
const mix = (s) => { for (let i = 0; i < s.length; i++) digest = (digest * 31 + s.charCodeAt(i)) >>> 0; };
function round(k) {
  const v = new Version('v' + k, k);
  digest = (digest + v.major + v.minor + v.patch + v.version.length) >>> 0;
  const p = k % 3 === 0 ? new Point(k, 1, 2) : new Point(k, 1);
  digest = (digest + p.sum + Object.keys(p).length) >>> 0;
  if (k % 50 === 0) kept.push(v, p);
  if (k % 97 === 0) mix(JSON.stringify(v) + Object.keys(p).join());
  if (k % 7 === 0) {
    const t = new Tagged('t' + k, k);
    digest = (digest + t.extra + Object.keys(t).length) >>> 0;
  }
  if (k % 11 === 0) {
    const r = Reflect.construct(Version, ['r' + k, k], Tagged);
    digest = (digest + (r instanceof Tagged ? 3 : 0) + (r.tag === undefined ? 5 : 0)) >>> 0;
    const q = Reflect.construct(Point, [k, 2], Version);
    digest = (digest + (q instanceof Version ? 7 : 0) + q.sum) >>> 0;
  }
  if (k % 13 === 0) digest = (digest + (new Version(v, k) === v ? 1 : 0)) >>> 0;
}
for (let k = 0; k < 4000; k++) round(k);
console.log('steady', digest, kept.length, Object.keys(kept[2]).join());
console.log(JSON.stringify(Object.getOwnPropertyDescriptor(kept[0], 'build')));

// A setter on the prototype intercepts the steady site's add from now on.
let seen = 0;
Object.defineProperty(Version.prototype, 'patch', {
  set(value) { seen += value; },
  get() { return -1; },
  configurable: true,
});
for (let k = 0; k < 600; k++) round(k);
const set = new Version('s', 5);
console.log('setter', seen, set.patch, Object.prototype.hasOwnProperty.call(set, 'patch'), Object.keys(set).length);
delete Version.prototype.patch;
for (let k = 0; k < 600; k++) round(k);
console.log('restored', digest, new Version('x', 6).patch);

// A read-only inherited name makes the strict add throw; a sealed prototype does not.
Object.defineProperty(Version.prototype, 'build', { value: 'ro', writable: false, configurable: true });
let thrown = 0;
for (let k = 0; k < 300; k++) {
  try { new Version('b', k); } catch (e) { thrown += e instanceof TypeError ? 1 : 0; }
}
delete Version.prototype.build;
Object.seal(Point.prototype);
const sealed = new Point(1, 2, 3);
console.log('readonly', thrown, Object.keys(sealed).join(), Object.isSealed(Point.prototype));
Object.freeze(Version.prototype);
for (let k = 0; k < 300; k++) round(k);
console.log('frozen-proto', digest, Object.keys(new Tagged('f', 4)).join());

// A receiver made non-extensible mid-construction refuses the rest of its adds.
function Partial(stop) {
  this.a = 1;
  if (stop) Object.preventExtensions(this);
  this.b = 2;
  this.c = 3;
}
let refused = 0;
for (let k = 0; k < 400; k++) {
  try { new Partial(k % 100 === 99); } catch (e) { refused += e instanceof TypeError ? 1 : 0; }
}
console.log('partial', refused);

// A constructor's own `prototype` replaced under steady constructions: receivers take the new
// one, of wide and of inline storage alike.
function Bag(n) { this.n = n; this.a = n + 1; this.b = n + 2; this.c = n + 3; }
function Pair(n) { this.n = n; }
let bagTotal = 0;
for (let k = 0; k < 3000; k++) {
  if (k === 1500) {
    Bag.prototype = { kind: 'second', size() { return -this.n; } };
    Pair.prototype = Bag.prototype;
  }
  if (k === 2500) {
    Object.defineProperty(Bag, 'prototype', { value: { kind: 'third', size() { return 0; } } });
  }
  const b = new Bag(k);
  const p = new Pair(k);
  bagTotal += (b.kind === undefined ? 1 : b.kind.length) + (b.size ? b.size() : b.n);
  bagTotal += (p instanceof Bag ? 2 : 0) + (p.kind === undefined ? 3 : p.kind.length);
}
console.log('bag', bagTotal, Object.getPrototypeOf(new Bag(1)).kind, new Pair(2).kind, Object.keys(new Bag(3)).join());

// Collections move reserved runs: everything kept still reads its fields in order.
const many = [];
for (let k = 0; k < 30000; k++) {
  many.push(new Version('g' + k, k));
  if (many.length > 2000) many.splice(0, 1000);
}
let check = 0;
for (const v of many) check = (check + v.minor + v.prerelease.length + v.version.length) >>> 0;
for (const v of kept) check = (check + Object.keys(v).length) >>> 0;
console.log('collected', many.length, check, Object.keys(many[many.length - 1]).join());
