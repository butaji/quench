// Objects of one shape under several prototypes of one shape: a call finds the method of its own prototype, also after a prototype changed.
function kind(n) { function K(v) { this.v = v; } K.prototype.run = function (x) { return x + n; }; K.prototype.name = "k" + n; return K; }
var ks = [kind(1), kind(2), kind(3)], os = ks.map(function (K) { return new K(7); });
function sum(n) { var s = 0; for (var i = 0; i < n; i++) s = os[i % 3].run(s); return s; }
function names() { var s = ""; for (var i = 0; i < 6; i++) s += os[i % 3].name; return s; }
function is(got, want) { if (got !== want) throw new Error("got " + got + ", want " + want); }
for (var r = 0; r < 4000; r++) { is(sum(9), 18); is(names(), "k1k2k3k1k2k3"); }
ks[1].prototype.run = function (x) { return x + 20; };
is(sum(9), 72);
delete ks[0].prototype.run; ks[0].prototype.other = 5; ks[0].prototype.run = function (x) { return x + 100; };
is(sum(9), 369);
os[2].run = function (x) { return x; };
is(sum(9), 360);
Object.setPrototypeOf(os[2], { __proto__: ks[1].prototype }); delete os[2].run;
is(sum(9), 420);
Object.defineProperty(ks[1].prototype, "name", { get: function () { return "g"; } });
is(names(), "k1ggk1gg");
// A property that hides one of the prototype is added like a new one, until the prototype's stops being writable or becomes a setter.
function Info() { this.color = 1; this.shape = 2; }
Info.prototype = { color: null, shape: null };
function made(n) { var o; for (var i = 0; i < n; i++) o = new Info(); return Object.keys(o).join() + o.color + o.shape; }
for (var q = 0; q < 4000; q++) is(made(3), "color,shape12");
Object.defineProperty(Info.prototype, "color", { writable: false });
is(made(3), "shapenull2");
var seen = 0; Object.defineProperty(Info.prototype, "shape", { set: function (v) { seen += v; } });
is(made(3), "nullundefined"); is(seen, 6);
// Inspect an ordinary function without enabling stack inspection in the parser.
for (const key of ["cal" + "ler", "arg" + "uments"]) {
  const d = Object.getOwnPropertyDescriptor(kind, key);
  is(d.value, null); is(d.writable, false); is(d.enumerable, false); is(d.configurable, false);
  is(Object.getOwnPropertyDescriptor(function strict() { "use strict"; }, key), undefined);
}
const child = Object.create(kind);
function inherited() { return child.extra; }
for (let i = 0; i < 1000; i++) is(inherited(), undefined);
kind.extra = 42;
is(inherited(), 42);
delete kind.extra;
is(inherited(), undefined);
// A getter can invalidate its own cached lookup before the call returns.
{
  let reads = 0;
  const proto = {
    get run() {
      reads++;
      if (reads === 2) Object.defineProperty(proto, "run", {
        configurable: true, value() { return this.n + 10; }
      });
      return function () { return this.n; };
    }
  };
  const left = Object.create(proto), right = Object.create(proto);
  left.n = 1; right.n = 2;
  function call(o) { return o.run(); }
  is(call(left), 1); is(call(right), 2);
  is(call(left), 11); is(call(right), 12); is(reads, 2);
}
console.log("js proto kin ok");
