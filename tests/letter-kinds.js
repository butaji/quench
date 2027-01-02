const t = (re, s) => console.log(String(re), [...s.matchAll(re)].map(m => m[0] + m.index).join());
const s = 'aÉé1٣ _-«»中😀ǅ\u0301 €+\u2028𐐀$';
t(/\p{L}/gu, s); t(/\p{Lu}/gu, s); t(/\P{L}/gu, s); t(/[\p{Nd}\p{M}]/gu, s); t(/[^\p{L}\p{N}]+/gu, s); t(/\p{ID_Start}\p{ID_Continue}*/gu, s);
t(/\p{gc=Ll}+/gu, s); t(/\p{General_Category=Symbol}/gu, s); t(/[\P{Any}a]/gu, s); t(/\p{Alphabetic}+/gu, s); t(/\p{Zs}/gu, s); t(/\p{P}/gu, s); t(/\p{Uppercase}/gu, s);
t(/\p{Ll}/giu, s); t(/[$_\u200C\u200D\p{ID_Continue}]*/guy, s);
console.log(/\p{L}/.test('p{L}'), /\pL/.test('pL'));
for (const p of ['\\p{Foo}', '\\p{gc=Any}', '\\p{L', '\\pL', '[\\p{Foo}]']) try { new RegExp(p, 'u'); console.log('ok', p) } catch (e) { console.log(e.message) }
var ünï = 1, 变量 = 2; console.log(ünï + 变量, { ª: 3 }.ª);
