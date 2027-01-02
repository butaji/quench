import def, {x, inc as plus, "odd name" as odd} from './b.mjs';
import * as ns from "./sub/c.mjs";
import './d.mjs'; import {late, own} from './e.mjs'
export const n = 42, {p, q: [r = 5]} = {p: 1, q: []}
export function f() { return n }
export default function named() { return 'named' }
print(def, x, odd); plus(); print(x, typeof ns, Object.keys(ns).join());
print(ns.deep, ns.default, ns.again(), own(), late);
const me = await import('./a2.mjs'); print(me.default(3), typeof me.K);
print(import.meta.url.slice(-5), (await import('./sub/c.mjs')) === ns, this);
try { x = 3 } catch (e) { print(e.name) }
let s = `a${{export: 1}.export}b`; print(s);
try { await import('./nope.mjs') } catch (e) { print('no such file') }
try { await import('./bad.mjs') } catch (e) { print(e.name) }
