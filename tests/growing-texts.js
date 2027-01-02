let s=''; for(let i=0;i<300000;i++) s+='ab'+(i%10); console.log(s.length, s.slice(-5), s==s+'' , s<s+'a');
let w='é'; for(let i=0;i<1000;i++){ w+='xy'+i; } console.log(w.length,w.slice(-6)); let o={}; o[w]=1; console.log(o[w],o[w+'']);
let a=s.slice(0,100), p=a+'1', q=p+'2', r=q+'3', r2=q+'4', r3=q+'é'; console.log(r.slice(-4),r2.slice(-4),r3.slice(-4),q.slice(-3),p.length,r3.length);
// What grew is a text like any other: a key, a part, a number, a pattern's subject, an argument.
let n = '1'; for (let i = 0; i < 80; i++) n += '0'; console.log(+n, n == 1e80, n * 1 === 1e80, BigInt(n) > 0n, n.charCodeAt(80), n[0], n[80], n[81]);
let j = '['; for (let i = 0; i < 60; i++) j += i + ','; j += '7]'; console.log(JSON.parse(j).length, JSON.stringify(j).length, /5(\d),7/.exec(j)[1], j.replace(/\d+,/g, '').length, j.split(',').length);
let c = 'return 1'; for (let i = 0; i < 60; i++) c += '+' + i; console.log(new Function(c)(), eval(c.slice(7)));
const m = new Map([[c, 5]]); console.log(m.get(c.slice(0, 9) + c.slice(9)), new Set([c, c + '', c + 'x']).size, [c, c + 'a', c].sort()[2] === c + 'a');
let t = ''; for (const x of c) t = x + t; console.log(t.length, [...t].reverse().join('') === c, c < t, c.toUpperCase().length, `${c}|${t}`.length);
try { let e = 'x'; for (let i = 0; i < 40; i++) e += 'yz'; throw new Error(e); } catch (e) { console.log(e.message.length, String(e).length); }
let d = 'é'; for (let i = 0; i < 70; i++) d += 'ü'; const d1 = d + 'a', d2 = d + 'b'; console.log(d1.length, d2[71], d1[71], d.slice(1).indexOf('a'), encodeURIComponent(d).length, d.slice(0, 0) + 'a' === 'a');
let u = 'q'; for (let i = 0; i < 70; i++) u += 'r'; const before = u; u += 'é'; console.log(before.length, u.length, u.charCodeAt(71), u.slice(0, 71) === before);
// Long pieces of a text, pieces of those, and what reads them.
let src = ''; for (let i = 0; i < 400; i++) src += 'w' + i + ' = ' + i * 3 + ';\n';
let rest = src, seen = 0, sum = 0; while (rest.length) { const m = /^(\w+) = (\d+);\n/.exec(rest); seen += m[1].length; sum += +m[2]; rest = rest.slice(m[0].length); } console.log(seen, sum);
const mid = src.slice(500, 3500), inner = mid.substring(300, 2000); console.log(inner === src.slice(800, 2500), inner.charCodeAt(5) === src.charCodeAt(805), inner[1699] === src[2499], inner[1700], inner.indexOf('w200') + 800 === src.indexOf('w200'));
console.log(mid.match(/w\d+/g).length, mid.replace(/\d/g, '').length, mid.search(/w150 /) + 500 === src.search(/w150 /), { [inner]: 4 }[src.slice(800, 2500)], inner < mid, inner.split('\n').length, JSON.stringify(inner).length);
const wd = src + 'é' + src, wp = wd.slice(100, 4000); console.log(wp.length, wp === src.slice(100, 4000), wd.slice(4000, 7000).length, /é/.test(wd.slice(1000)), /é/.test(wd.slice(1000, 3000)), (inner + 'tail').slice(-6), (mid + inner).length);
