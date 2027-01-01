// Optional local data check. See the resource setup in README.md.
function check(actual, expected) {
  if (actual !== expected) throw new Error(actual + " differs from " + expected);
}

function rejects(locale, options, type) {
  try {
    new Intl.NumberFormat(locale, options);
  } catch (error) {
    if (error instanceof type) return;
    throw error;
  }
  throw new Error("Expected " + type.name);
}

check(new Intl.NumberFormat("en-US").format(1234), "1,234");
check(new Intl.NumberFormat("de-DE").format(1234.5), "1.234,5");
check(new Intl.NumberFormat("fr").format(1234.5), "1\u202f234,5");
check(new Intl.NumberFormat("en", {style: "currency", currency: "USD"}).format(1234), "$1,234.00");
check(new Intl.PluralRules("en").select(2), "other");
rejects("bad_tag", {}, RangeError);
rejects("en", {style: "currency"}, TypeError);
console.log("Intl checks passed");
