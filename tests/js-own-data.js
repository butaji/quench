// Data files read out of the program itself: time zones, locales and Unicode names must be the files' own text.
var out = [];
["UTC", "Europe/Paris", "America/New_York", "Asia/Kolkata", "Australia/Sydney"].forEach(function (z) {
  out.push(new Intl.DateTimeFormat("en-US", { timeZone: z, dateStyle: "short", timeStyle: "long" }).format(0));
});
["en-US", "de", "ja"].forEach(function (l) {
  out.push(new Intl.NumberFormat(l, { style: "currency", currency: "EUR" }).format(1234.5));
  out.push(new Intl.DateTimeFormat(l, { dateStyle: "long", timeZone: "UTC" }).format(0));
  out.push(new Intl.PluralRules(l).select(1));
});
out.push("\u01c4 \u1e9b\u0323".normalize("NFKC"), /^\p{Script=Greek}+$/u.test("\u03b1\u03b2"), /^\p{RGI_Emoji}$/v.test("\ud83d\udc68\u200d\ud83d\udc69\u200d\ud83d\udc67"));
console.log(out.join("|"));
