// The language's own library, each usual function once.
type Row = { id: number; name: string; tags: string[]; at?: Date };
enum Level { Low = 1, High }
const enum Flag { A = 'a' }
abstract class Shape { static made = 0; #size: number; constructor(size: number) { this.#size = size; Shape.made++; } get size() { return this.#size; } set size(n) { this.#size = n; } abstract area(): number; toString() { return `${this.constructor.name}(${this.area()})`; } }
class Square extends Shape { area() { return super.size ** 2; } }
class Odd extends Error { constructor(m: string, readonly code = 7) { super(m, { cause: 'none' }); this.name = 'Odd'; } }
const out: unknown[] = [];
const say = (...xs: unknown[]) => { out.push(...xs); };
const rows: Row[] = Array.from({ length: 6 }, (_, i) => ({ id: i, name: 'n' + (i * 7 % 5), tags: ['x', 'y'].slice(i % 2) }));

// Arrays.
const nums = [5, 3, 9, 1, 7, 3];
say([...nums].sort((a, b) => a - b), nums.toSorted(), nums.map(x => x * 2).filter(x => x > 6).reduce((a, b) => a + b, 0), nums.reduceRight((a, b) => a - b));
say(nums.indexOf(3), nums.lastIndexOf(3), nums.includes(9), nums.find(x => x > 5), nums.findIndex(x => x > 5), nums.findLast(x => x < 5), nums.some(x => x > 8), nums.every(x => x > 0), nums.at(-1));
const list = nums.slice(1, 4); list.push(2, 4); list.unshift(0); list.pop(); list.shift(); list.splice(1, 1, 8, 8); list.reverse(); list.fill(1, 0, 1);
say(list.concat([1], 2), list.join('-'), [[1, [2]], [3]].flat(2), rows.flatMap(r => r.tags), Array.isArray(list), Array.of(1, 2), new Array(3).fill(0), list.with(0, 4), list.toReversed());
nums.forEach((n, i) => { if (i > 4) say(n); });
for (const [i, r] of rows.entries()) if (i % 2) say(r.name); else continue;
for (const k in rows[0]) say(k);
rows.sort((a, b) => a.name.localeCompare(b.name) || b.id - a.id); say([...nums.keys()], [...nums.values()]);

// Objects, maps and sets.
const { id, ...rest } = rows[0], both = { ...rest, id: id ?? 1, extra: rest.at?.getTime() };
say(Object.keys(both), Object.values(both), Object.entries(both), Object.fromEntries([['a', 1]]), Object.assign({}, both), Object.freeze({ z: 1 }), Object.isFrozen(both), 'id' in both, Object.hasOwn(both, 'id'), both.hasOwnProperty('x'));
say(Object.getOwnPropertyNames(both), Object.getPrototypeOf(both) === Object.prototype, Object.create(null), Object.groupBy(rows, r => r.name), Object.defineProperty({}, 'p', { get: () => 1, enumerable: true })); delete (both as any).extra;
const map = new Map<string, number>(); for (const r of rows) map.set(r.name, (map.get(r.name) ?? 0) + 1); map.delete('n0'); map.forEach((v, k) => say(k, v));
const set = new Set([1, 2, 2, 3]); set.add(4); set.delete(1); say([...map].length, map.has('n1'), map.size, [...map.keys()], [...map.values()], [...map.entries()], set.has(2), [...set], set.size, set.union(new Set([9])));
const weak = new WeakMap<object, number>(); weak.set(both, 1); say(weak.get(both), new WeakSet([both]).has(both), Symbol('s').toString(), Symbol.for('k').description, Reflect.ownKeys(both)); map.clear();
say(new Proxy({ a: 1 }, { get: (t, k) => Reflect.get(t, k) ?? 'none' }).a);

// Texts and regular expressions.
const text = '  The quick, Brown fox: 12 jumps & 7 naps. café 😀  ', t = text.trim();
say(t.toUpperCase(), t.toLowerCase(), t.split(' '), t.split(''), t.split(/,\s*/), t.slice(4, 9), t.substring(2, 5), t.indexOf('fox'), t.lastIndexOf('a'), t.includes('Brown'), t.startsWith('The'), t.endsWith('.'), t.charAt(1), t.charCodeAt(1), t.codePointAt(2), t[3]);
say(t.replace('fox', 'dog'), t.replaceAll(' ', '_'), t.replace(/(\w+) (\w+)/g, '$2 $1'), t.replace(/\d+/g, d => String(+d + 1)), text.trimStart(), text.trimEnd(), 'ab'.padStart(5, '.'), 'ab'.padEnd(5), 'ab'.repeat(3), 'a'.concat('b'), 'é'.normalize('NFD').length, String.fromCharCode(65), String.fromCodePoint(128512), String.raw`a\n`, 'a'.localeCompare('b'), [...t].length);
const re = /(?<word>[a-z]+)\s+(?<n>\d+)/gi; let m: RegExpExecArray | null; while ((m = re.exec('ab 12, Cd 34'))) say(m.index, m.groups!.word, m[2]);
say(/^[\w.+-]+@[\w-]+\.[\w.]+$/.test('me@example.org'), t.match(/\d+/g), t.match(/(q)(u)/), [...t.matchAll(/[A-Z]\w+/g)].map(x => x[0]), t.search(/fox/), /\p{L}+/u.exec('été')?.[0], /a.c/s.test('a\nc'), /(?<=\$)\d+/.exec('$42')?.[0], new RegExp('a|b', 'y').sticky, /x{2,3}?|[^\s\d]$/m.source, 'a\tb\r\nc'.split(/\r?\n/), t.search(/(\w)\1/));

// Numbers, dates and JSON.
say((3.14159).toFixed(2), (255).toString(16), (0.5).toString(2), parseInt('42px', 10), parseFloat('2.5e3'), Number('0x1f'), Number.isInteger(4), Number.isFinite(1 / 0), Number.isNaN(NaN), isNaN(1), (1234.5).toPrecision(3), (1e21).toString(), (12345).toExponential(2), Number.MAX_SAFE_INTEGER, Number.EPSILON, 7 % 3, 2 ** 10, -7 >> 1, -7 >>> 28, 5 & 3 | 8 ^ 1, ~5, 1 << 4);
say((1234567.891).toLocaleString(), (1234567.891).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 }), new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' }).format(12.5));
say(Math.max(...nums), Math.min(1, 2), Math.floor(1.5), Math.ceil(1.5), Math.round(1.5), Math.trunc(-1.5), Math.abs(-1), Math.sqrt(16), Math.pow(2, 3), Math.log(2), Math.log2(8), Math.log10(100), Math.exp(1), Math.sin(1), Math.cos(1), Math.tan(1), Math.atan2(1, 2), Math.hypot(3, 4), Math.sign(-2), Math.cbrt(27), Math.random() < 1, Math.imul(3, 4), Math.PI);
say(10n ** 20n, BigInt(5) * 3n, BigInt.asUintN(8, 300n), 7n / 2n, (123n).toString(), Number(9n), 5n > 3n);
const day = new Date('2024-02-29T12:34:56.789Z'), later = new Date(day); later.setUTCDate(day.getUTCDate() + 1); later.setHours(3, 4, 5); later.setMonth(5); later.setMinutes(1);
say(day.toISOString(), day.getTime(), +later > +day, Date.now() > 0, Date.UTC(2020, 1, 1), Date.parse('2020-01-01'), day.getFullYear(), day.getMonth(), day.getDate(), day.getDay(), day.getHours(), day.getMinutes(), day.getSeconds(), day.getUTCFullYear(), day.getUTCMonth(), day.getUTCDay(), day.getUTCHours(), day.toJSON(), String(day), day.toLocaleDateString('en-US'), new Date(2020, 0, 5).toDateString(), new Date(NaN).getTime());
say(JSON.stringify({ rows, day, n: null, u: undefined, nest: [1.5, 'q"\n', true] }), JSON.stringify(rows, null, 2), JSON.stringify({ a: 1, b: 2 }, ['a']), JSON.stringify({ a: 1n }, (_, v) => typeof v === 'bigint' ? String(v) : v), JSON.parse('{"a":[1,2,{"b":null}],"c":"\\u00e9","d":-1.5e3,"e":true}'), JSON.parse('[1]', (_, v) => v), structuredClone({ a: new Date(0), b: [1] }));

// Bytes.
const bytes = new Uint8Array([1, 2, 3, 250]), view = new DataView(new ArrayBuffer(16)); view.setUint32(0, 0xdeadbeef); view.setFloat64(8, 1.5, true); view.setInt16(4, -2, true);
say(view.getUint32(0), view.getUint8(1), view.getFloat64(8, true), view.getInt16(4, true), bytes.subarray(1, 3), bytes.slice(1), new Uint8Array(4), new Float64Array([1, 2]).map(x => x / 2), new Uint32Array(bytes.buffer), new Int32Array(3).fill(2), new Uint16Array([1, 2]).reduce((a, b) => a + b), Uint8Array.from([1, 2]), new Float32Array(2).length);
new Uint8Array(8).set(bytes, 2); say(new TextEncoder().encode('é'), new TextDecoder().decode(bytes.subarray(0, 2)), btoa('ab'), atob('YWI='), encodeURIComponent('a b&c/é'), decodeURIComponent('a%20b'), encodeURI('a b'), escape('é'));

// Control: classes, errors, generators, iterators, promises and timers.
const sq = new Square(3); sq.size += 1; say(`${sq}`, sq instanceof Shape, Shape.made, Level[2], Level.High, Flag.A, typeof sq, typeof say, void 0);
function* walk(n: number): Generator<number, string, unknown> { for (let i = 0; i < n; i++) yield i; yield* [7, 8]; return 'end'; }
say([...walk(3)], walk(1).next(), Iterator.from([1, 2, 3]).map(x => x + 1).take(2).toArray(), Array.from(walk(2), x => x * 2));
try { throw new Odd('bad'); } catch (e) { if (e instanceof Odd) say(e.name, e.message, e.code, e.cause, String(e), e.stack!.split('\n').length); } finally { say('done'); }
for (const f of [() => (null as any).x, () => JSON.parse('{'), () => (undefined as any)(), () => new Array(-1)]) try { f(); } catch (e) { say((e as Error).constructor.name, (e as Error).message); }
outer: for (let i = 0; ; i++) { switch (i) { case 0: continue outer; case 1: break; default: break outer; } do { i++; } while (i < 3); }
const sum = (a: number, b = 2, ...more: number[]) => more.reduce((x, y) => x + y, a + b); say(sum(1), sum.call(null, 1, 1), sum.apply(null, [1, 2, 3]), sum.bind(null, 1)(5), sum.length, sum.name, (function (this: unknown) { return arguments.length; })()); let q: number | null = null; q ??= 3; q ||= 4; q &&= 5;
const wait = (ms: number) => new Promise<number>(done => setTimeout(done, ms, ms)); async function* later2() { yield 1; await null; yield 2; }
say(await Promise.all([wait(1), 2]), await Promise.race([wait(5), Promise.resolve(3)]), await Promise.allSettled([Promise.reject(new Odd('no'))]), await Promise.any([Promise.resolve(1)]), await wait(1).then(x => x + 1).catch(() => 0).finally(() => say('end'))); for await (const x of later2()) say(x);
await new Promise<void>(done => { queueMicrotask(() => say('micro')); setImmediate(() => say('soon')); const every = setInterval(() => { clearInterval(every); done(); }, 1); clearTimeout(setTimeout(say, 50)); });
console.log(out.length); console.log('%s is %d%% of %j', 'x', 50, { a: 1 }); console.log(rows, map, set, sq, day, bytes, [undefined, null, 1n, 'q', Symbol('z'), /r/g, say], new Odd('shown').message); console.error('note'); console.table(rows.slice(0, 2), ['id', 'name']); console.warn({ deep: { a: { b: { c: 1 } } } }); console.info(-0, [1.5, , 3]);
