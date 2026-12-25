// The rest of a long text may share the text it came from: every way to read it gives what a copy gives.
const line = (i) => `let v${i} = f(${i}, 'x${i}'); // note ${i}\n`;
let all = ""; for (let i = 0; i < 400; i++) all += line(i);
const copy = (s) => s.split("").join("");
const same = (name, f, s) => { const run = (t) => { try { return JSON.stringify(f(t)); } catch (e) { return String(e); } }; const a = run(s), b = run(copy(s)); if (a !== b) console.log("differs", name, a.slice(0, 200), b.slice(0, 200)); };
const ways = {
  length: (s) => s.length, first: (s) => s[0], last: (s) => s[s.length - 1], past: (s) => [s[s.length], s[-1], s.charAt(-1), s.charAt(1e9), s.charCodeAt(-1), s.charCodeAt(s.length)],
  chars: (s) => [s.charAt(3), s.charCodeAt(4), s.codePointAt(5), s.at(-2), s[7]], half: (s) => [s.charAt(1.7), s.charCodeAt(NaN), s.charAt("2")],
  slices: (s) => [s.slice(1), s.slice(-3), s.slice(2, 9), s.slice(9, 2), s.slice(0), s.slice(5).slice(5), s.substring(4), s.substring(9, 3), s.substr(3, 4), s.substr(-4)],
  exec: (s) => { const m = /(\w+)\s(\w+)?/.exec(s); return [m, m.index, m.input === s, m.input.length]; }, start: (s) => [/^\w+/.exec(s), /^;/.test(s), /^$/.test(s), /^.*$/.exec(s)],
  multi: (s) => [/^\w+/m.exec(s)?.index, /\blet\b/.exec(s)?.index, /(?<=f\()\d+/.exec(s)?.[0], /(?<!\w)v/.exec(s)?.index, /\B\w/.exec(s)?.index], end: (s) => [/\d+\n$/.exec(s)?.index, /.$/s.exec(s)?.index],
  sticky: (s) => { const r = /\w/y, out = []; for (const at of [0, 1, 4, 5]) { r.lastIndex = at; out.push(r.test(s), r.lastIndex); } return out; }, global: (s) => { const r = /\d+/g, out = []; for (let i = 0; i < 5; i++) out.push(r.exec(s)?.index, r.lastIndex); return out; },
  indices: (s) => /(v)(\d+)/d.exec(s).indices, named: (s) => /(?<name>v\d+)/.exec(s).groups.name, match: (s) => [s.match(/v\d+/), s.match(/v\d+/g).length, s.match("f"), [...s.matchAll(/x\d/g)].length],
  legacy: (s) => { /(\d+), /.test(s); return [RegExp.$1, RegExp["$&"], RegExp["$`"], RegExp["$'"].length, RegExp.input === s]; }, search: (s) => [s.search(/;/), s.indexOf("="), s.lastIndexOf("n"), s.includes("note"), s.startsWith("let"), s.endsWith("\n")],
  replace: (s) => [s.replace(/v/, "w"), s.replace("f", (m, at, t) => at + ":" + t.length), s.replace(/\d/g, "").length], split: (s) => [s.split("\n").length, s.split(/;/)[1]],
  join: (s) => [s + "end", "begin" + s, `${s}|${s}`, s.concat("a", 1), (s + "x").slice(3)], order: (s) => [s < "m", s > "a", s === copy(s), s == copy(s), Object.is(s, copy(s))], keys: (s) => { const o = {}; o[s] = 1; return [Object.keys(o)[0] === s, o[copy(s)], new Map([[s, 2]]).get(copy(s)), new Set([s, copy(s)]).size, copy(s) in o]; },
  kinds: (s) => [typeof s, !!s, String(s) === s, Number(s), parseInt(s.slice(5)), JSON.stringify(s).length, s.toUpperCase().length, s.trim().length, [...s].length, Array.from(s)[2], Object(s).length, new String(s)[1]],
  arrays: (s) => [[s, 1].indexOf(copy(s)), [copy(s)].includes(s), [s, "a"].sort()[0].length, [s].join().length], custom: (s) => { const r = /v\d/; r.exec = function (t) { return [t.length, t === copy(s)]; }; return [r[Symbol.match](s), r.test(s)]; },
};
const texts = [all, all.slice(17), all.slice(all.length - 700), all.slice(1, -1), all.slice(40).slice(40), all.replace("note", "n\u00f6te"), all.replace("note", "n\u00f6te").slice(30), "\n" + all, ("\n" + all).slice(1), all.slice(all.indexOf("v3") + 1)];
for (const [name, f] of Object.entries(ways)) for (let i = 0; i < texts.length; i++) { same(name + " " + i, f, texts[i]); same(name + " rest " + i, f, texts[i].slice(3)); same(name + " again " + i, f, texts[i].slice(3).slice(1).slice(1)); }
// A lexer that drops what it read
const lex = (s) => { const out = []; let m; while (s) { if ((m = s.match(/^\s+/))) { s = s.slice(m[0].length); continue; } m = /^(\w+|'[^']*'|\/\/.*|.)/.exec(s); out.push(m[1]); s = s.substring(m[0].length); } return out; };
const tokens = lex(all); console.log(tokens.length, tokens.slice(0, 14).join(" "), tokens.at(-1));
const chars = (s) => { let n = 0; while (s.length) { if (s[0] === "v" || s.charAt(0) === "n") n += s.charCodeAt(1); s = s.slice(1); } return n; }; console.log(chars(all));
// Pieces kept for long stay right after the text they came from is gone
let kept = []; for (let r = 0; r < 50; r++) { let t = all + r; kept.push(t.slice(100), t.slice(9000)); t = null; } console.log(kept.every((k, i) => k === (all + (i >> 1)).slice(i & 1 ? 9000 : 100)));
