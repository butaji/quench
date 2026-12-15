const log = [];
const a = Promise.resolve(1);
new Promise(r => r(a)).then(v => log.push('b' + v));
Promise.resolve().then(() => log.push('t1')).then(() => log.push('t2')).then(() => log.push('t3'));
class P extends Promise {}
new Promise(r => r(P.resolve(2))).then(v => log.push('c' + v));
const d = Promise.resolve(3);
Object.defineProperty(d, 'constructor', { get() { log.push('ctor-get'); return Promise; } });
new Promise(r => r(d)).then(v => log.push('e' + v));
new Promise(r => r(Promise.reject(new Error('x')))).catch(error => log.push('g:' + error.message));
const h = Promise.resolve(4);
Object.defineProperty(h, 'constructor', { get() { throw new Error('boom'); } });
new Promise(r => r(h)).catch(error => log.push('h:' + error.message));
setTimeout(() => console.log(log.join(' ')), 0);
