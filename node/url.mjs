// WHATWG URLs as a record { scheme, user, pass, host, port, path, query, frag }; path is a list, or a string when it is opaque.
const PORT = { http: 80, https: 443, ws: 80, wss: 443, ftp: 21, file: null }, TYPE = { http: 0, https: 2, ws: 3, ftp: 4, wss: 5, file: 6 }, NONE = 0xffffffff;
const special = (u) => u.scheme in PORT;
export default {
  url(N) {
    const parts = new Uint32Array(9);
    const esc = (s, set) => /^[\w./-]*$/.test(s) ? s : s.toWellFormed().replace(/[^\x20-\x7e]|[ "#%'<>?@[\\\]^`{|}/:;=&$+,!()*~]/gu, (c) => c > '~' || c < ' ' || set.includes(c) ? Array.from(N.enc(c), (b) => '%' + (b + 256).toString(16).slice(1).toUpperCase()).join('') : c);
    const FRAG = ' "<>`', QUERY = ' "#<>', PATH = ' "#<>?`{}', USER = PATH + '/:;=@[\\]^|';
    const unpct = (s) => { if (!s.includes('%')) return s; const b = N.enc(s), o = []; for (let i = 0; i < b.length; i++) { const h = b[i] === 37 ? String.fromCharCode(b[i + 1], b[i + 2]) : ''; if (/^[0-9a-f]{2}$/i.test(h)) { o.push(parseInt(h, 16)); i += 2; } else o.push(b[i]); } return N.dec(Uint8Array.from(o)); };
    const puny = () => { const p = N.process, was = p.noDeprecation; p.noDeprecation = true; try { return N.require('punycode'); } finally { p.noDeprecation = was; } };
    const plain = (d) => { const wide = /(^|\.)xn--/.test(d) ? puny().toUnicode(d) : ''; if (wide && (/[\x80-\x9f]/.test(wide) || puny().toASCII(wide) !== d)) throw new RangeError(d); return d; };
    const ascii = (d) => /^[\x00-\x7f]*$/.test(d) ? plain(d.toLowerCase()) : puny().toASCII(d.replace(/[\u00ad\u200b\u2060\ufeff]/g, '').normalize('NFKC').toLowerCase().normalize('NFC').replace(/\u3002/g, '.'));
    const num = (p) => { if (p === '') return NaN; const [r, d] = /^0x/i.test(p) ? [16, p.slice(2)] : p.length > 1 && p[0] === '0' ? [8, p.slice(1)] : [10, p]; if (d === '') return 0; return (r === 16 ? /^[0-9a-f]+$/i : r === 8 ? /^[0-7]+$/ : /^\d+$/).test(d) ? parseInt(d, r) : NaN; };
    const ipv4 = (h) => { const p = h.split('.'); if (p.length > 1 && p.at(-1) === '') p.pop(); const l = p.at(-1); if (!/^\d+$/.test(l) && !/^0x[0-9a-f]*$/i.test(l)) return h; const n = p.map(num); if (p.length > 4 || n.some(isNaN) || n.slice(0, -1).some((x) => x > 255) || n.at(-1) >= 256 ** (5 - n.length)) return null; const v = n.slice(0, -1).reduce((a, x, i) => a + x * 256 ** (3 - i), n.at(-1)); return [24, 16, 8, 0].map((s) => Math.floor(v / 2 ** s) % 256).join('.'); };
    const ipv6 = (h) => {
      const m = /^(.*:)(\d+)\.(\d+)\.(\d+)\.(\d+)$/.exec(h); if (m) { const d = m.slice(2).map(Number); if (d.some((x, i) => x > 255 || String(x) !== m[i + 2])) return null; h = m[1] + (d[0] << 8 | d[1]).toString(16) + ':' + (d[2] << 8 | d[3]).toString(16); }
      const halves = h.split('::'); if (halves.length > 2) return null; const g = halves.map((x) => x === '' ? [] : x.split(':')); if (g.flat().some((x) => !/^[0-9a-f]{1,4}$/i.test(x))) return null;
      const have = g.flat().length; if (halves.length === 1 ? have !== 8 : have > 7) return null; const w = [...g[0], ...Array(8 - have).fill('0'), ...(g[1] ?? [])].map((x) => parseInt(x, 16));
      let at = -1, len = 1; for (let i = 0; i < 8; i++) { let j = i; while (w[j] === 0) j++; if (j - i > len) { at = i; len = j - i; } i = Math.max(i, j - 1); } const s = w.map((x) => x.toString(16)); return '[' + (at < 0 ? s.join(':') : s.slice(0, at).join(':') + '::' + s.slice(at + len).join(':')) + ']';
    };
    const hostOf = (h, sp) => { if (h[0] === '[') return h.at(-1) === ']' ? ipv6(h.slice(1, -1)) : null; if (!sp) return /[\0\t\n\r #/:<>?@[\\\]^|]/.test(h) ? null : esc(h, ''); let d; try { d = ascii(unpct(h)); } catch { return null; } return d === '' || /[\0-\x20"#%/:<>?@[\\\]^`{|}\x7f]/.test(d) ? null : ipv4(d); };
    const authority = (u, s) => {
      const sp = special(u), end = s.search(sp ? /[/\\]/ : /\//), a = end < 0 ? s : s.slice(0, end), i = a.lastIndexOf('@');
      if (i >= 0) { const c = a.slice(0, i), k = c.indexOf(':'); u.user = esc(k < 0 ? c : c.slice(0, k), USER); u.pass = k < 0 ? '' : esc(c.slice(k + 1), USER); }
      if (!hostPort(u, a.slice(i + 1), i >= 0)) return null; return end < 0 ? '' : s.slice(end);
    };
    const hostPort = (u, s, creds) => { const m = /^(\[[^\]]*\]|[^:]*)(?::(\d*))?$/.exec(s); if (!m) return false; if (m[1] === '') { if (special(u) || creds || m[2] !== undefined) return false; u.host = ''; return true; } const h = hostOf(m[1], special(u)); if (h === null || +m[2] > 65535) return false; u.host = h; u.port = m[2] && +m[2] !== PORT[u.scheme] ? +m[2] : null; return true; };
    const paths = (u, base, s) => {
      const out = [...base], segs = (special(u) ? s.replaceAll('\\', '/') : s).split('/'), drive = (x) => u.scheme === 'file' && /^[a-z][:|]$/i.test(x);
      segs.forEach((g, i) => { const last = i === segs.length - 1, dots = g.length > 6 ? g : g.replace(/%2e/gi, '.'); if (dots === '..') { if (!(out.length === 1 && drive(out[0]))) out.pop(); if (last) out.push(''); } else if (dots === '.') { if (last) out.push(''); } else out.push(!out.length && drive(g) ? g[0] + ':' : esc(g, PATH)); }); return out;
    };
    const parse = (input, base) => {
      let s = input.replace(/^[\0-\x20]+|[\0-\x20]+$/g, '').replace(/[\t\n\r]/g, ''), i = s.indexOf('#'); const u = { scheme: '', user: '', pass: '', host: null, port: null, path: [], query: null, frag: null };
      if (i >= 0) { u.frag = esc(s.slice(i + 1), FRAG); s = s.slice(0, i); }
      const setQuery = (q) => { u.query = q === null ? null : esc(q, special(u) ? QUERY + "'" : QUERY); }; let q = null;
      const m = /^([a-z][a-z0-9+.-]*):/i.exec(s), full = s; i = s.indexOf('?'); if (i >= 0) { q = s.slice(i + 1); s = s.slice(0, i); }
      const abs = (r) => { const p = r[0] === '/' || special(u) && r[0] === '\\'; u.path = p ? paths(u, [], r.slice(1)) : r === '' ? special(u) ? [''] : [] : paths(u, [], r); };
      const sl = (r) => special(u) ? /^[/\\]{2}/.test(r) : r.startsWith('//');
      if (m && (i < 0 || m[0].length <= i)) {
        u.scheme = m[1].toLowerCase(); s = s.slice(m[0].length); setQuery(q);
        if (u.scheme === 'file') { if (base?.scheme !== 'file') base = null; } else if (special(u)) { if (base?.scheme !== u.scheme || s.startsWith('//')) { s = authority(u, s.replace(/^[/\\]+/, '')); if (s === null) return null; abs(s); return u; } } else if (sl(s)) { s = authority(u, s.slice(2)); if (s === null) return null; abs(s); return u; } else { if (s[0] === '/') abs(s); else u.path = esc(s, '').replace(/ $/, u.query === null && u.frag === null ? ' ' : '%20'); return u; }
      } else { if (!base) return null; if (typeof base.path === 'string') return full === '' && u.frag !== null ? { ...base, frag: u.frag } : null; u.scheme = base.scheme; setQuery(q); }
      if (u.scheme === 'file') {
        u.host = ''; if (/^[/\\]{2}/.test(s)) { const r = s.slice(2), e = r.search(/[/\\]/), h = e < 0 ? r : r.slice(0, e); if (/^[a-z][:|]$/i.test(h)) { abs(r); return u; } if (h !== '') { const d = hostOf(h, true); if (d === null) return null; u.host = d === 'localhost' ? '' : d; } abs(e < 0 ? '' : r.slice(e)); return u; }
        if (base) u.host = base.host; else { abs(s); return u; }
      } else if (sl(s)) { s = authority(u, special(u) ? s.replace(/^[/\\]+/, '') : s.slice(2)); if (s === null) return null; abs(s); return u; }
      if (u.scheme !== 'file') Object.assign(u, { user: base.user, pass: base.pass, host: base.host, port: base.port });
      if (s === '') { u.path = base.path; if (q === null) u.query = base.query; } else if (s[0] === '/' || special(u) && s[0] === '\\') { abs(s); if (u.scheme === 'file' && /^[a-z]:$/i.test(base.path[0]) && !/^[a-z]:$/i.test(u.path[0])) u.path.unshift(base.path[0]); } else u.path = paths(u, base.path.slice(0, -1), s);
      return u;
    };
    const show = (u, into = parts) => {
      let h = u.scheme + ':'; into[0] = h.length; into[4] = into[6] = into[7] = NONE; into[8] = TYPE[u.scheme] ?? 1;
      if (u.host !== null) { h += '//' + u.user; into[1] = h.length; if (u.pass) h += ':' + u.pass; into[2] = h.length; if (u.user || u.pass) h += '@'; h += u.host; into[3] = h.length; if (u.port !== null) { h += ':' + u.port; into[4] = u.port; } } else { into[1] = into[2] = into[3] = h.length; if (Array.isArray(u.path) && u.path.length > 1 && u.path[0] === '') h += '/.'; }
      into[5] = h.length; h += typeof u.path === 'string' ? u.path : u.path.map((p) => '/' + p).join(''); if (u.query !== null) { into[6] = h.length; h += '?' + u.query; } if (u.frag !== null) { into[7] = h.length; h += '#' + u.frag; } return h;
    };
    // A URL that is written as it would be shown needs no parser, only its places; nor does a plain name beside such a base.
    const FINAL = /^(https?|wss?|ftp|file):\/\/((?:(?!xn--)[a-z0-9-]+\.)*(?!xn--)[a-z][a-z0-9-]*)?(:[1-9]\d{0,4})?((?:\/(?!\.{1,2}(?:[/?#]|$))[\w@+.,:;=&!$'()*~-]*)+)(\?[\w@+.,:;=&!$()*~/?%-]*)?(#[\w@+.,:;=&!$'()*~/?%-]*)?$/;
    const final = (s) => {
      const m = FINAL.exec(s); if (!m || (m[1] === 'file') !== (m[2] === undefined) || m[3] && (m[1] === 'file' || +m[3].slice(1) > 65535 || +m[3].slice(1) === PORT[m[1]])) return;
      const host = m[1].length + 3, end = host + (m[2]?.length ?? 0), path = end + (m[3]?.length ?? 0), query = path + m[4].length, frag = query + (m[5]?.length ?? 0);
      parts[0] = host - 2; parts[1] = parts[2] = host; parts[3] = end; parts[4] = m[3] ? +m[3].slice(1) : NONE; parts[5] = path; parts[6] = m[5] ? query : NONE; parts[7] = m[6] ? frag : NONE; parts[8] = TYPE[m[1]]; return s;
    };
    const beside = (s, b) => b !== undefined && /^(?:\.\/)?[\w@+,=~-][\w@+.,=~/-]*$/.test(s) && /^[a-z]+:\/\/[^/?#\\]*\/[^?#]*$/.test(b) ? b.slice(0, b.lastIndexOf('/') + 1) + s.replace(/^\.\//, '') : s;
    const both = (s, b) => { let base = null; if (b !== undefined) { base = parse(String(b)); if (!base) return null; } return parse(String(s), base); };
    const bad = (input, base) => { const { ERR_INVALID_URL: E } = N.require('internal/errors').codes; throw base !== undefined ? new E(input, base) : new E(input); };
    const set = [
      (u, v) => { const m = /^([a-z][a-z0-9+.-]*)(:|$)/i.exec(v), s = m?.[1].toLowerCase(); if (!m || (s in PORT) !== special(u) || s === 'file' && (u.user || u.pass || u.port !== null) || u.scheme === 'file' && u.host === '') return; u.scheme = s; if (u.port === PORT[s]) u.port = null; },
      (u, v) => { if (typeof u.path === 'string') return; v = v.replace(/[\t\n\r]/g, '').replace(special(u) ? /[/\\?#].*$/s : /[/?#].*$/s, ''); const m = /^(\[[^\]]*\]|[^:]*)(?::(\d*))?/.exec(v), old = u.port, t = { ...u }; if (!hostPort(t, m[0].replace(/:$/, ''), !!(u.user || u.pass || old !== null))) return; Object.assign(u, t); if (!m[2]) u.port = old; },
      (u, v) => { if (typeof u.path === 'string') return; v = v.replace(/[\t\n\r]/g, '').replace(special(u) ? /[/\\?#].*$/s : /[/?#].*$/s, ''); if (/^[^[]*:/.test(v)) return; if (v === '') { if (!special(u) && !u.user && !u.pass && u.port === null) u.host = ''; return; } const h = hostOf(v, special(u)); if (h !== null) u.host = h; },
      (u, v) => { if (!u.host || u.scheme === 'file') return; if (v === '') { u.port = null; return; } const m = /^\d+/.exec(v.replace(/[\t\n\r]/g, '')); if (m && +m[0] <= 65535) u.port = +m[0] === PORT[u.scheme] ? null : +m[0]; },
      (u, v) => { if (u.host && u.scheme !== 'file') u.user = esc(v, USER); }, (u, v) => { if (u.host && u.scheme !== 'file') u.pass = esc(v, USER); },
      (u, v) => { if (typeof u.path === 'string') return; v = v.replace(/[\t\n\r]/g, ''); u.path = paths(u, [], (special(u) ? /^[/\\]/ : /^\//).test(v) ? v.slice(1) : v); if (!special(u) && v === '') u.path = []; u.path = u.path.map((p) => p.replaceAll('#', '%23').replaceAll('?', '%3F')); },
      (u, v) => { v = v.replace(/[\t\n\r]/g, ''); u.query = v === '' ? null : esc(v.replace(/^\?/, ''), special(u) ? QUERY + "'" : QUERY); }, (u, v) => { v = v.replace(/[\t\n\r]/g, ''); u.frag = v === '' ? null : esc(v.replace(/^#/, ''), FRAG); },
    ];
    const uni = (h) => puny().toUnicode(h);
    return {
      urlComponents: parts, canParse: (s, b) => both(s, b) !== null, domainToASCII: (d) => { const u = parse('ws://' + d); return u?.host ?? ''; }, domainToUnicode: (d) => { const u = parse('ws://' + d); return u ? uni(u.host) : ''; },
      parse(s, b, raise) { const done = final(beside(s, b)); if (done !== undefined) return done; const u = both(s, b); if (u) return show(u); if (raise) bad(s, b); },
      update(href, action, v) { if (action === 9) { const u = parse(v); return u ? show(u) : false; } const u = parse(href); set[action](u, v); return show(u); },
      getOrigin: (s) => { const u = parse(s); if (!u) bad(s); return special(u) && u.scheme !== 'file' ? `${u.scheme}://${u.host}${u.port === null ? '' : ':' + u.port}` : 'null'; },
      format(href, hash, unicode, search, auth) { const u = parse(href); if (!hash) u.frag = null; if (unicode && u.host) u.host = uni(u.host); if (!search) u.query = null; if (!auth) u.user = u.pass = ''; return show(u, []); },
      pathToFileURL(p, win, host) { const text = 'file://' + p.replace(/[%\\\n\r\t?#[\]^|~]/g, (c) => win && c === '\\' ? '/' : '%' + (c.charCodeAt(0) + 256).toString(16).slice(1).toUpperCase()), done = win ? undefined : final(text); if (done !== undefined) return done; const u = parse(text); if (win && (host = host?.replace(/[/?#].*/s, ''))) u.host = hostOf(host, true) ?? bad(p); return show(u); },
    };
  },
};
