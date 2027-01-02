// Numbers, lists, plurals, times and dates as people write them in several places.
const say = (...a) => console.log(a.join(' | '));
const places = ['ar-SA', 'zh-TW', 'en-US', 'en-GB', 'fr-CA', 'de-DE', 'hi-IN', 'ja-JP', 'pt-PT', 'ru-RU', 'es-ES', 'sw-KE', 'sv-SE', 'th-TH', 'tr-TR'];
const a = new Date(Date.UTC(2024, 4, 7, 13, 4, 5)), b = new Date(Date.UTC(2024, 4, 7, 21, 30)), c = new Date(Date.UTC(2025, 0, 31));
for (const p of places) {
  const n = o => new Intl.NumberFormat(p, o);
  say(p, n().format(-1234567.891), n({ style: 'percent' }).format(0.256), n({ maximumSignificantDigits: 3 }).format(12345), n({ minimumFractionDigits: 2 }).format(1.005), n().format(1234));
  for (const currencyDisplay of ['symbol', 'code', 'name']) say(n({ style: 'currency', currency: 'EUR', currencyDisplay }).format(-1234.5), n({ style: 'currency', currency: 'JPY', currencyDisplay }).format(2));
  for (const unitDisplay of ['long', 'short', 'narrow']) say(n({ style: 'unit', unit: 'kilometer', unitDisplay }).format(1), n({ style: 'unit', unit: 'day', unitDisplay }).format(3), n({ style: 'unit', unit: 'fahrenheit', unitDisplay }).format(11));
  say([0, 1, 2, 3, 5, 11, 21, 1.5].map(x => new Intl.PluralRules(p).select(x)), [1, 2, 3, 4, 11, 22].map(x => new Intl.PluralRules(p, { type: 'ordinal' }).select(x)));
  for (const type of ['conjunction', 'disjunction', 'unit']) say(new Intl.ListFormat(p, { type }).format(['a', 'b']), new Intl.ListFormat(p, { type, style: 'narrow' }).format(['a', 'b', 'c', 'igloo']));
  for (const numeric of ['always', 'auto']) { const r = new Intl.RelativeTimeFormat(p, { numeric }); say(r.format(-1, 'day'), r.format(2, 'weeks'), r.format(0, 'year'), r.format(-5.5, 'hour')); }
  for (const s of ['full', 'long', 'medium', 'short']) {
    const d = new Intl.DateTimeFormat(p, { dateStyle: s, timeStyle: s });
    say(d.format(a), d.formatRange(a, b), d.formatRange(a, c), new Intl.DateTimeFormat(p, { dateStyle: s }).formatRange(a, c));
  }
  say(a.toLocaleString(p), a.toLocaleDateString(p, { month: 'long', day: 'numeric' }), a.toLocaleTimeString(p, { hour: '2-digit', minute: '2-digit', hour12: false }), (5.25).toLocaleString(p));
}
say(JSON.stringify(new Intl.NumberFormat('de', { style: 'currency', currency: 'EUR' }).formatToParts(-1234.5)));
say(JSON.stringify(new Intl.DateTimeFormat('en-US', { dateStyle: 'long', timeStyle: 'short' }).formatToParts(a)));
say(Intl.getCanonicalLocales('EN-us'), Intl.DateTimeFormat().resolvedOptions().timeZone, Intl.NumberFormat('fr').resolvedOptions().locale, new Intl.Locale('zh-hant-tw').script, [3, 10, 2].map(Intl.NumberFormat('en').format));
say(['b', 'a', 'C'].sort(Intl.Collator('en').compare));
for (const f of [() => new Intl.NumberFormat('x'), () => new Intl.NumberFormat('en', { style: 'currency' }), () => new Intl.DateTimeFormat('en').format(NaN), () => Intl.ListFormat('en')]) try { f(); say('no error') } catch (e) { say(e.name) }
