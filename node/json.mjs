// V8's texts for what JSON.parse refuses. The text is read again only when the engine has refused it.
const AT = ['Unexpected number in JSON', 'Unexpected string in JSON'], ESC = /\\(?:["\\/bfnrt]|u[\da-fA-F]{4})/y, SPACE = /[ \t\r\n]*/y;
export const why = (t) => {
  let p = 0; const open = [], skip = (re) => { re.lastIndex = p; const m = re.exec(t); if (m) p += m[0].length; return m; };
  const at = (s) => { const lines = t.slice(0, p).split(/\r\n|\r|\n/); throw `${s} at position ${p} (line ${lines.length} column ${lines.at(-1).length + 1})`; };
  const token = () => {
    const c = t[p]; if (c === undefined) throw 'Unexpected end of JSON input';
    if (/[-\d]/.test(c)) at(AT[0]); if (c === '"') at(AT[1]);
    if (/^(undefined|NaN|Infinity|\[object Object\])$/.test(t)) throw `"${t}" is not valid JSON`;
    const a = Math.max(0, p - 10), z = Math.min(t.length, p + 10), near = t.length > 40 ? `${a ? '...' : ''}"${t.slice(a, z)}"${z < t.length ? '... ' : ' '}` : `"${t}" `;
    throw `Unexpected token '${c}', ${near}is not valid JSON`;
  };
  const string = () => {
    for (p++; ;) {
      const c = t[p]; if (c === undefined) at('Unterminated string in JSON'); if (c === '"') { p++; return; }
      if (c < ' ') at('Bad control character in string literal in JSON');
      if (c !== '\\') p++; else if (!skip(ESC)) { p++; if (t[p] === undefined) token(); if (t[p] !== 'u') at('Bad escaped character in JSON'); p++; while (/[\da-fA-F]/.test(t[p] ?? '')) p++; at('Bad Unicode escape in JSON'); }
    }
  };
  const digits = (s) => { if (!skip(/\d+/y)) at(s); };
  const number = () => {
    if (t[p] === '-') { p++; if (!/\d/.test(t[p] ?? '')) at('No number after minus sign in JSON'); }
    if (t[p] === '0') { p++; if (/\d/.test(t[p] ?? '')) at(AT[0]); } else skip(/\d+/y);
    if (t[p] === '.') { p++; digits('Unterminated fractional number in JSON'); }
    if (/[eE]/.test(t[p] ?? '')) { p++; skip(/[-+]/y); digits('Exponent part is missing a number in JSON'); }
  };
  const key = (s) => { if (t[p] !== '"') at(s); string(); skip(SPACE); if (t[p] !== ':') at("Expected ':' after property name in JSON"); p++; };
  try {
    for (;;) { // a value, then what closes
      skip(SPACE); const c = t[p];
      if (c === '{') { p++; skip(SPACE); if (t[p] !== '}') { key("Expected property name or '}' in JSON"); open.push('}'); continue; } p++; }
      else if (c === '[') { p++; skip(SPACE); if (t[p] !== ']') { open.push(']'); continue; } p++; }
      else if (c === '"') string(); else if (/[-\d]/.test(c ?? '')) number();
      else { const w = { t: 'true', f: 'false', n: 'null' }[c]; if (!w) token(); for (const x of w) { if (t[p] !== x) token(); p++; } }
      for (;;) {
        skip(SPACE); const end = open.at(-1);
        if (!end) { if (p < t.length) at('Unexpected non-whitespace character after JSON'); return undefined; }
        if (t[p] === end) { p++; open.pop(); continue; }
        if (t[p] !== ',') at(end === '}' ? "Expected ',' or '}' after property value in JSON" : "Expected ',' or ']' after array element in JSON");
        p++; if (end === '}') { skip(SPACE); key('Expected double-quoted property name in JSON'); } break;
      }
    }
  } catch (e) { if (typeof e !== 'string') throw e; return e; }
};
export default (parse) => ({ parse(text, reviver) {
  try { return parse(text, reviver); } catch (e) { if (e?.message === 'Source text is not valid.') Object.defineProperty(e, 'message', { value: why(`${text}`) ?? e.message }); throw e; }
} }).parse;
