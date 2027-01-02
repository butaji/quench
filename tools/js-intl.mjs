// Regenerate qc/js/locales.qc from the ICU data of the Node that runs this.
const locales = 'ar-SA zh-CN zh-TW da-DK en-US en-GB en-CA en-AU fr-FR fr-CA de-DE hi-IN it-IT ja-JP ko-KR pt-BR pt-PT ru-RU es-ES es-MX sw-KE sv-SE th-TH tr-TR vi-VN'.split(' ')
const currencies = 'USD EUR JPY INR NGN GBP CNY BRL CAD AUD CHF MXN KRW RUB SEK DKK TRY THB VND SAR KES'.split(' ')
const styles = ['long', 'short', 'narrow'], widths = ['full', 'long', 'medium', 'short']
const same = a => a.every(x => JSON.stringify(x) === JSON.stringify(a[0]))
const only = a => same(a) ? a[0] : a
const numeral = new Set(['integer', 'group', 'decimal', 'fraction'])
// A pattern is a text with {n} where the number is, {t} or {t:what} for a part that isn't only text.
const pattern = parts => {
  let s = ''
  for (const p of parts) if (numeral.has(p.type)) { if (!s.endsWith('{n}')) s += '{n}' } else s += p.type === 'literal' ? p.value : p.type === 'minusSign' ? '{-}' : `{${p.type[0]}:${p.value}}`
  return s
}
const numbers = [...Array(201).keys(), 1000, 1000000, 0.5, 1.5, 2.5, 1.1]
const data = l => {
  const number = o => new Intl.NumberFormat(l, o), plain = number(), rules = new Intl.PluralRules(l), kinds = {}
  for (const n of numbers) kinds[rules.select(n)] ??= n
  const names = rules.resolvedOptions().pluralCategories
  const plural = f => { const r = {}; for (const k of names) { const n = kinds[k]; if (n !== undefined) r[k] = f(n) } ; return same(Object.values(r)) ? r.other : r }
  const at = (f, t, n) => f.formatToParts(n).find(p => p.type === t)?.value
  const big = plain.formatToParts(12345678).filter(p => p.type === 'integer').map(p => p.value.length)
  const sign = (o, n) => { const a = pattern(number(o).formatToParts(n)), b = pattern(number(o).formatToParts(-n)).replace('\u061c{-}','{-}'), early = o.style === 'percent' || o.currencyDisplay && o.currencyDisplay !== 'name'; if (b !== (early ? '{-}' + a : a.replace('{n}','{-}{n}'))) console.error(l, JSON.stringify(o), a, b); return a }
  return {
    z: plain.format(0).codePointAt(0), x: plain.format(NaN), g: at(plain, 'group', 1234567), d: at(plain, 'decimal', 1.5), m: plain.format(-1).slice(0, -1),
    s: [big.at(-1), big.at(-2)], q: at(plain, 'group', 1234) ? 1 : 2,
    p: sign({ style: 'percent' }, 0.05),
    c: Object.fromEntries(currencies.map(c => [c, [...['symbol', 'narrowSymbol', 'code'].map(d => sign({ style: 'currency', currency: c, currencyDisplay: d }, 5)), plural(n => sign({ style: 'currency', currency: c, currencyDisplay: 'name', minimumFractionDigits: 0 }, n))]])),
    l: Object.fromEntries(['conjunction', 'disjunction', 'unit'].map(t => [t[0], only(styles.map(s => {
      const f = new Intl.ListFormat(l, { type: t, style: s }), between = a => { const s = f.format(a), at = a.map(x => s.indexOf(x)); if (at[0] || at.at(-1) !== s.length - 1) throw new Error(l + ' list ' + s); return at.slice(1).map((e, i) => s.slice(at[i] + 1, e)) }
      return [...between(['1', '2']), ...between(['1', '2', '3', '4'])]
    }))])),
    r: Object.fromEntries('year quarter month week day hour minute second'.split(' ').map(u => [u, only(styles.map(s => {
      const f = new Intl.RelativeTimeFormat(l, { style: s }), auto = new Intl.RelativeTimeFormat(l, { style: s, numeric: 'auto' }), r = [plural(n => pattern(f.formatToParts(n, u))), plural(n => pattern(f.formatToParts(-n, u)))]
      const said = {}; for (const n of [-3, -2, -1, 0, 1, 2, 3]) { const t = auto.format(n, u); if (t !== f.format(n, u)) said[n] = t }
      return [...r, said]
    }))])),
    u: Object.fromEntries(Intl.supportedValuesOf('unit').map(u => [u, only(styles.map(d => plural(n => sign({ style: 'unit', unit: u, unitDisplay: d }, n))))])),
  }
}

const day = (y, m, d, h = 3, i = 4, s = 5) => new Date(Date.UTC(y, m - 1, d, h, i, s))
const two = n => n < 10 ? '0' + n : '' + n
const fields = {
  year: [d => d.getUTCFullYear(), 'y'], month: [d => d.getUTCMonth() + 1, 'M'], day: [d => d.getUTCDate(), 'd'],
  minute: [d => d.getUTCMinutes(), 'm'], second: [d => d.getUTCSeconds(), 's'] }
const shorter = a => { const k = [...new Set(a.map(x => JSON.stringify(x)))]; return [a.map(x => k.indexOf(JSON.stringify(x))).join(''), ...k.map(x => JSON.parse(x))] }
const dates = l => {
  const names = [], zero = new Intl.NumberFormat(l).format(0).codePointAt(0)
  const plain = s => s.replace(/./gu, c => { const n = c.codePointAt(0) - zero; return n >= 0 && n < 10 ? n : c })
  const ahead = new Intl.DateTimeFormat(l).resolvedOptions().calendar === 'buddhist' ? 543 : 0
  const named = list => { const k = names.findIndex(x => JSON.stringify(x) === JSON.stringify(list)); return k < 0 ? names.push(list) - 1 : k }
  const index = { month: d => d.getUTCMonth(), weekday: d => d.getUTCDay(), dayPeriod: d => d.getUTCHours() }
  const probes = { month: [...Array(12).keys()].map(m => day(2024, m + 1, 7)), weekday: [...Array(7).keys()].map(d => day(2024, 1, 7 + d)), dayPeriod: [...Array(24).keys()].map(h => day(2024, 1, 7, h)) }
  const letter = { month: 'M', weekday: 'E', dayPeriod: 'a' }
  // What a part writes of the date D; OF gives the part's text for another date, or is absent in a range, where the lists are there already.
  const token = (t, v, d, of, twelve, like) => {
    if (t === 'literal') return v
    const n = plain(v)
    const k = { hour: d.getUTCHours(), day: d.getUTCDate(), month: d.getUTCMonth() + 1 }[t]
    if (like && (n === '' + k && k > 9 || letter[t] && names[parseInt(like.slice(2))]?.[index[t](d)] === v)) return like
    if (t === 'hour') { const h = d.getUTCHours(), k = twelve ? h % 12 || 12 : h; if (n === '' + k) return twelve ? '{h}' : '{H}'; if (n === two(k)) return twelve ? '{hh}' : '{HH}'; throw new Error(l + ' hour ' + v + ' ' + twelve) }
    if (t === 'year') { const y = d.getUTCFullYear() + ahead; if (n === '' + y) return '{y}'; if (n === two(y % 100)) return '{yy}'; throw new Error(l + ' year ' + v) }
    if (fields[t]) { const [f, c] = fields[t], k = f(d); if (n === '' + k) return `{${c}}`; if (n === two(k)) return `{${c}${c}}` }
    if (letter[t]) {
      if (of) { let list = probes[t].map(of); if (t === 'dayPeriod' && list.every((x, h) => x === list[h < 12 ? 0 : 12])) list = [list[0], list[12]]; return `{${letter[t]}${named(list)}}` }
      const k = names.findIndex(x => x.length === { month: 12, weekday: 7, dayPeriod: x.length }[t] && !(t === 'dayPeriod' && ![2, 24].includes(x.length)) && x[x.length === 2 ? index[t](d) / 12 | 0 : index[t](d)] === v)
      if (k < 0) throw new Error(l + ' ' + t + ' ' + v)
      return `{${letter[t]}${k}}`
    }
    return `{${t === 'era' ? 'G' : 'z'}${named(v)}}`
  }
  const one = o => {
    const f = new Intl.DateTimeFormat(l, o), d = day(2024, 1, 7), twelve = f.resolvedOptions().hour12
    return f.formatToParts(d).map((p, i) => token(p.type, p.value, d, e => f.formatToParts(e)[i].value, twelve)).join('')
  }
  const between = (o, whole) => {
    const f = new Intl.DateTimeFormat(l, o), a = day(2024, 1, 8), twelve = f.resolvedOptions().hour12
    const last = s => s.replace(/\{([^}]*)\}/g, '{~$1}')
    const on = e => {
      const first = { month: whole.match(/{M\d+}/)?.[0], weekday: whole.match(/{E\d+}/)?.[0] }, s = f.formatRangeToParts(a, e).map(p => {
        const end = () => last(token(p.type, p.value, e, undefined, twelve, first[p.type]))
        if (p.source === 'endRange') return end()
        try { return first[p.type] = token(p.type, p.value, a, undefined, twelve, first[p.type]) } catch { return end() }
      }).join('')
      return s === whole ? 0 : s.startsWith(whole) && s.endsWith(last(whole)) ? [s.slice(whole.length, s.length - last(whole).length)] : s
    }
    return [on(day(2025, 9, 9, 20, 6, 7)), on(day(2024, 9, 9, 20, 6, 7)), on(day(2024, 1, 9, 20, 6, 7)), on(day(2024, 1, 8, 20, 6, 7)), on(day(2024, 1, 8, 4, 6, 7)), on(day(2024, 1, 8, 3, 6, 7)), on(day(2024, 1, 8, 3, 4, 7))]
  }
  const S = [undefined, ...widths], styled = {}
  const parts = {}
  for (const weekday of [undefined, 'short', 'long']) for (const year of [undefined, 'numeric']) for (const month of [undefined, 'numeric', 'short', 'long']) for (const d of [undefined, 'numeric']) if (weekday || year || month || d)
    parts[(weekday ? weekday[0] + 'E' : '') + (year ? 'y' : '') + (month ? { n: 'M', s: 'sM', l: 'lM' }[month[0]] : '') + (d ? 'd' : '')] = one({ weekday, year, month, day: d })
  for (const hour12 of [true, false]) for (const [k, o] of Object.entries({ h: {}, hm: { minute: 'numeric' }, hms: { minute: 'numeric', second: 'numeric' } })) parts[(hour12 ? 'a' : '') + k] = one({ hour: 'numeric', ...o, hour12 })
  parts.ms = one({ minute: 'numeric', second: 'numeric' }); parts.m = one({ minute: 'numeric' }); parts.s = one({ second: 'numeric' })
  const both = one({ year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric' }), h12 = new Intl.DateTimeFormat(l, { hour: 'numeric' }).resolvedOptions().hour12
  parts.join = both.replace(parts.yMd, '{0}').replace(parts[h12 ? 'ahm' : 'hm'], '{1}')
  if (parts.join.length > 9) console.error(l, parts.join)
  for (const dateStyle of S) for (const timeStyle of S) {
    const o = { dateStyle, timeStyle }, p = one(o)
    styled[(dateStyle ?? '-')[0] + (timeStyle ?? '-')[0]] = [p, ...shorter(between(o, p))]
  }
  return { y: ahead, h: h12, n: names, p: parts, s: styled }
}
const all = Object.fromEntries(locales.map(l => [l, {...data(l), t: dates(l)}]))
// Only what differs from the locale it is like.
const like = l => l !== 'en-US' && l.startsWith('en-') ? 'en-US' : { 'fr-CA': 'fr-FR', 'es-MX': 'es-ES', 'pt-PT': 'pt-BR' }[l]
const plain = x => x !== null && typeof x === 'object' && !Array.isArray(x)
const less = (a, b) => { const r = {}; for (const k in b) if (!(k in a)) throw new Error('nothing for ' + k); for (const k in a) if (JSON.stringify(a[k]) !== JSON.stringify(b[k])) r[k] = plain(a[k]) && plain(b[k]) && Object.keys(b[k]).every(x => x in a[k]) ? less(a[k], b[k]) : a[k]; return r }
const texts = locales.map(l => [l, JSON.stringify(like(l) ? { like: like(l), ...less(all[l], all[like(l)]) } : all[l])])
import { writeFileSync } from 'node:fs'
const quoted = s => '"' + s.replace(/[\\"]/g, '\\$&') + '"'
writeFileSync(process.argv[2], `;; Generated by tools/js-intl.mjs from ICU ${process.versions.icu}, CLDR ${process.versions.cldr}: how the Intl of js/library.qc writes in each locale.\n(data (JS-LOCALES)\n${texts.map(([l, t]) => `  (${quoted(l)} ${quoted(t)})`).join('\n')})\n`)
