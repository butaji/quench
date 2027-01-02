// Regular expressions on texts that are not all ASCII.
const show = m => m ? m.index + ':' + [...m].map(x => x === undefined ? '-' : JSON.stringify(x)).join() : 'null';
const t = (re, s) => console.log(String(re), show(re.exec(s)));
(function () {
  t(/é/, 'aé'); t(/é+/, 'aééb'); t(/[é]/, 'xé'); t(/[^é]/, 'éa'); t(/./, 'é'); t(/^.$/, '中');
})();
(function () {
  t(/^.$/, '😀'); t(/^.$/u, '😀'); t(/^..$/, '😀');
})();
(function () {
  t(/[à-ÿ]+/, 'abçdé'); t(/[\u0400-\u04ff]+/, 'x Привет y'); t(/\u4e2d(.)/, '中é'); t(/[\u4e00-\u9fa5]{2}/, 'a中文b'); t(/[^\x00-\x7F]/, 'abé'); t(/[^\u0000-\u00ff]/, 'é中');
})();
(function () {
  t(/\s+/, 'é\u00a0\u3000x'); t(/\S+/, '\u00a0é中 x'); t(/^\s+|\s+$/g, '\ufeffx'); t(/[\s\uFEFF\xA0]+/, 'é\ufeff\xa0 x'); t(/\w+/, 'éabc中'); t(/\W/, 'aé');
})();
(function () {
  t(/\bb/, 'éb'); t(/[\s\S]+/, 'é\n中');
})();
(function () {
  t(/é/i, 'É'); t(/[é-ü]/i, 'É'); t(/привет/i, 'ПРИВЕТ'); t(/[^é]/i, 'É'); t(/É/i, 'é'); t(/σ/i, 'ς');
})();
(function () {
  t(/(é)\1/, 'éé'); t(/(.)\1/, 'éüü'); t(/(.)\1/i, 'éÉ'); t(/(中|é)x\1/, 'éx中 中x中');
})();
(function () {
  t(/😀/, 'a😀'); t(/😀/u, 'a😀b'); t(/[😀]/u, 'a😀b'); t(/[😀-😂]+/u, 'x😀😁😂y'); t(/\u{1f600}/u, '😀'); t(/\ud83d\ude00/u, '😀');
})();
(function () {
  t(/\ud83d/, '😀'); t(/\ud83d/u, '😀'); t(/[^a]/u, '😀'); t(/(.)(.)$/u, 'é中😀');
})();
(function () {
  t(/^é$/m, 'a\né\nb'); t(/a$/m, 'a\u2028b'); t(/./, '\u2028'); t(/^b/m, 'é\u2029b'); t(/(?<=é)x/, 'éx'); t(/(?<!é)x/, 'éxx');
})();
(function () {
  t(/(?<é>.)/, '中');
})();
(function () {
  let m = /(?<名>.)(?<b>.)/.exec('中é'); console.log(m.groups.名, m.groups.b);
})();
(function () {
  console.log('aébéc'.replace(/é/g, '-'), 'aébéc'.replace(/[a-c]/g, 'ü'), 'é a é'.replace(/(é) /, '$1中'), '中a中'.replace(/a/, x => x + 'é'), 'x'.replace(/x/, 'é'), 'aéa'.replace(/a/g, ''));
})();
(function () {
  console.log('é,中;a'.split(/[,;]/).join('|'), 'é中'.split(/(?:)/).join('|'), '😀a'.split(/(?:)/u).length, 'é1中2'.match(/\d/g).join(), 'é1中2'.search(/中/), 'éa'.match(/a/).index);
})();
(function () {
  let re = /./gu, n = 0, r, s = '😀é😁x'; while (r = re.exec(s)) { n++; console.log(r.index, re.lastIndex) }
})();
(function () {
  let big = 'é word '.repeat(3000), w = /\w+/g, c = 0; while (w.exec(big)) c++; console.log(c);
})();
(function () {
  console.log(new RegExp('[é中]+').source, new RegExp('é', 'g').test('É'), /é/.source, String(/中/g), RegExp.escape ? RegExp.escape('é\u00a0') : 'é\\xa0');
})();
(function () {
  console.log('ab😀'.replace(/(?:)/gu, '-'), 'é'.replace(/(?:)/g, '-'), 'é中'.replaceAll(/./g, '$&$&'), [...'é1ü2'.matchAll(/(.)(\d)/g)].map(x => x[1] + x.index).join());
})();
(function () {
  console.log(/[aàáâãäåāăąǻέεёєэệ]/.test('ą'), /^[\w.\u00c0-\u024f]+$/.test('Łódź.x'), /[\u{10000}-\u{10ffff}]/u.test('x'), /^[^\u{10000}-\u{10ffff}]$/u.test('é'));
})();
(function () {
  try { new RegExp('(é') } catch (e) { console.log(e.message) }
})();
