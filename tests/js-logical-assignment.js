let gets = 0, sets = 0, rhs = 0, keys = 0, receiver = false, current = false;
const o = {
  get x() { gets++; return current; },
  set x(v) { sets++; receiver = this === o; current = v; }
};
let result = o.x &&= (++rhs, true);
if (result !== false || gets !== 1 || sets !== 0 || rhs !== 0) throw Error('and short-circuit');
current = true;
result = o.x ||= (++rhs, 9);
if (result !== true || gets !== 2 || sets !== 0 || rhs !== 0) throw Error('or short-circuit');
current = null;
result = o[(() => { keys++; return 'x'; })()] ??= (++rhs, 7);
if (result !== 7 || gets !== 3 || sets !== 1 || rhs !== 1 || keys !== 1 || !receiver || current !== 7) throw Error('computed nullish assignment');

let privateGets = 0, privateSets = 0, privateRhs = 0, privateCurrent = false, privateReceiver = false;
class C {
  get #field() { privateGets++; return privateCurrent; }
  set #field(v) { privateSets++; privateReceiver = this instanceof C; privateCurrent = v; }
  stop() { return this.#field &&= (++privateRhs, 1); }
  write() { return this.#field ||= (++privateRhs, 2); }
}
const c = new C();
const stopped = c.stop();
if (stopped !== false || privateGets !== 1 || privateSets !== 0 || privateRhs !== 0) throw Error('private and short-circuit');
privateCurrent = true;
const skipped = c.write();
if (skipped !== true || privateGets !== 2 || privateSets !== 0 || privateRhs !== 0) throw Error('private or short-circuit');
privateCurrent = false;
const written = c.write();
if (written !== 2 || privateGets !== 3 || privateSets !== 1 || privateRhs !== 1 || !privateReceiver || privateCurrent !== 2) throw Error('private or write');
print('public', gets, sets, rhs, keys, receiver, result);
print('private', privateGets, privateSets, privateRhs, privateReceiver, written);
function four(a) { return a || 4; }
function locals(p, q) {
  let y = 0, x = p, r = (x ||= four()), s = [q &&= q + 1, 1], t = (p ??= q > 1 && q < 9) ? 1 : 2;
  for (let k = 0; y ||= (q, 7), k < 2; k++);
  return [x, r, s, t, p, q, y];
}
print(JSON.stringify([locals(0, 1), locals(3, 0), locals(null, 2)]));
