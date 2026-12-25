// The built-in promise is settled as data: what a program can see of it stays as the specification says.
const log = [], say = (x) => log.push(x);
const tick = async (name, n) => { for (let i = 0; i < n; i++) { await null; say(name + i); } };
Promise.resolve().then(() => Promise.resolve().then(() => say("inner"))).then(() => say("outer"));
tick("t", 6);
(async () => { try { await Promise.reject(new Error("no")); } catch (e) { say("caught " + e.message); } })();
new Promise((r) => r({ then(ok) { say("then called"); ok(1); ok(2); } })).then((v) => say("thenable " + v));
new Promise((r, j) => { r(1); j(2); }).then((v) => say("first " + v), () => say("wrong"));
Promise.reject(3).then(() => 0, (x) => x + 1).then((v) => say("kept " + v));
Promise.reject(4).then(() => 0).catch((x) => say("passed " + x));
Promise.resolve(5).then(() => { throw 6; }).catch((x) => say("thrown " + x));
const self = Promise.resolve().then(() => self); self.catch((e) => say(e.constructor.name));
class Own extends Promise { static made = 0; constructor(f) { super(f); Own.made++; } }
const own = Own.resolve(1).then((v) => v + 1); say(own instanceof Own); say(Own.made); own.then((v) => say("own " + v));
const odd = Promise.resolve(7); let asked = 0; Object.defineProperty(odd, "constructor", { get() { asked++; return Own; } });
say(odd.then((v) => v) instanceof Own); say(asked); (async () => { say("awaited " + await odd); say(asked); })();
setTimeout(() => {
  const was = Promise.prototype.then; let seen = 0;
  Promise.prototype.then = function (...a) { seen++; return was.apply(this, a); };
  (async () => { await (async () => Promise.resolve(1))(); Promise.prototype.then = was; say("patched " + seen); console.log(log.join("|")); })();
}, 5);
