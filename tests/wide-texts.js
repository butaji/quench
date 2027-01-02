// Texts are units of 16 bits.
(function () {
  function hex(s) { let o = ''; for (let i = 0; i < s.length; i++) o += s.charCodeAt(i).toString(16) + ' '; return o }
  let s = 'aé中😀z';
  console.log(s, s.length, hex(s));
  console.log([...s].length, [...s].map(c => c.length).join());
  console.log(s.charAt(1), s[2], hex(s[3]), s.at(-1), s.codePointAt(3), s.codePointAt(4), s.codePointAt(0));
  console.log(s.indexOf('中'), s.indexOf('z'), s.lastIndexOf('é'), s.indexOf('q'), 'abc'.indexOf('é'), s.includes('😀'), s.startsWith('aé'), s.endsWith('z'));
  console.log(s.slice(1, 3), s.substring(0, 2), s.substr(-1), s.slice(-3).length, s.slice(0, 1) === 'a', s.slice(5) === 'z');
  console.log(s.split('').length, s.split('中').join('|'), 'é,ü,a'.split(',').join(';'));
  console.log(String.fromCharCode(0x41, 0xe9, 0x4e2d, 0xd83d, 0xde00), String.fromCodePoint(0x1f600, 65), String.fromCharCode(0x1f600).length);
  let t = ''; for (let i = 0; i < 300; i += 37) t += String.fromCharCode(i + 60); console.log(t, t.length);
  console.log('é' < 'z', 'é' > 'z', 'é' === '\u00e9', 'é' == 'e\u0301', '\uffff' > '😀', 'é' < 'éa', ['ü', 'a', 'é', '中', '😀', '\uffee'].sort().join(' '));
  let o = { é: 1, '中': 2, "😀": 3 }; o['ü'] = 4; console.log(Object.keys(o).join(), o.é + o['中'] + o['\ud83d\ude00'], 'ü' in o, JSON.stringify(o));
  let m = new Map([['é', 1], ['0\u0430', 2]]); console.log(m.get('\xe9'), m.get('0' + 'а'), m.get('00\u0004'), m.has('a'));
  console.log(hex('\ud83d'), hex('\ud83d' + '\ude00'), ('\ud83d' + '\ude00') === '😀', '[\ud83d]', JSON.stringify('\ud83d x \ude00 😀 \u2028 é'), JSON.parse('"\\ud83d\\ude00é\\u00e9"'), JSON.parse('{"é":"ü中"}').é);
  console.log('ÀÉß ŉ ǆ İ ΣΑΣ ﬁ я'.toUpperCase(), 'ÀÉẞ Ǆ İ ΣΑΣ Σ Я Å K'.toLowerCase(), hex('K'.toLowerCase()), 'ÿ'.toUpperCase(), 'straße'.toUpperCase(), '𐐨'.toUpperCase() === '𐐀');
  console.log('\u00a0\ufeff x é \u3000'.trim() + '|', '\u2003a'.trimStart() + '|', 'é'.padStart(4, '中') + '|' + 'é'.padEnd(3, '-') + '|', 'é'.repeat(3), 'aéb'.concat('ü', 1));
  console.log(encodeURIComponent('é中😀 a&'), encodeURI('é/ü?'), decodeURIComponent('%C3%A9%F0%9F%98%80x'), escape('é中 a'), unescape('%E9%u4E2D'));
  try { encodeURIComponent('\ud800') } catch (e) { console.log(e.name) }
  console.log(parseInt('\u00a012é'), parseFloat('\ufeff1.5中'), Number('\u00a012\u3000'), +'é', Number(''), isNaN('\u2028'));
  console.log(`é${1}中${'ü'}`, 'é\
ü', '\u{1f600}'.length, /* é */ '\xe9');
  let long = 'é'.repeat(1000) + 'x'; console.log(long.length, long.indexOf('x'), long.slice(998).length, (long + long).lastIndexOf('x'));
  console.log(new Function('a', 'return a + "é中"')('ü'), eval('"é😀".length'));
  console.log('é'.localeCompare('é'), 'a\u0301'.normalize === undefined, Symbol('é').toString(), Symbol('中').description);
  for (const c of 'é😀\ud83dx') console.log(hex(c));
  let { length } = 'é中'; console.log(length, Object.keys('é中').join(), 'é中'.hasOwnProperty(1));
  console.log(String.raw`é\u00e9`, ((a, ...b) => a.raw[0] + b.length)`\é${1}`);
  console.log(btoa('é'), atob('6Q==') === 'é', hex(atob('6Q==')));
  console.log('abc'.replace('b', 'é'), 'aéa'.replace('é', '$&$&'), 'aéa'.replaceAll('a', '中'), 'é'.replace('é', 'e') === 'e');
})()
;(function () {
let s=Symbol('é'); console.log(s.toString(), s.description, String(s), typeof s, Symbol('e').toString());
console.log('ab'.hasOwnProperty(1), 'ab'.hasOwnProperty('length'), 'aba'.replace('b','$&$&'));
})()
const a="131052-308T"; console.log(!!a.match(/^\d{6}[\-A\+]\d{3}[0-9ABCDEFHJKLMNPRSTUVWXY]{1}$/), a.match(/^\d{6}[\-A\+]/)?.[0], /[0-9ABCDEFHJKLMNPRSTUVWXY]{1}$/.test(a), parseInt(a.slice(0,6),10), 1e3*parseInt(a.slice(0,6),10), (1e3*parseInt(a.slice(0,6),10)+parseInt(a.slice(7,10),10)), (1e3*parseInt(a.slice(0,6),10)+parseInt(a.slice(7,10),10))%31, 131052308%31, 1e3*131052, "0123456789ABCDEFHJKLMNPRSTUVWXY"[(1e3*131052+308)%31], a.slice(10,11), "abc"[1.0], "abc"[2e0], "abc"[5%3], "abc"[1e3%3]);
const o=[5,6,7]; console.log(o[1e3%3],o[4/2], "abc".charAt(4/2), new Map([[2,1]]).get(4/2), ({2:5})[4/2]);
