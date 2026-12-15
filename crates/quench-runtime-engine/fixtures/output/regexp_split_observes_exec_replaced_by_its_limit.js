// forms: Specialized
// `@@split` converts an object limit after constructing its splitter, which observes a
// prototype `exec` the conversion installs.
const r = /a/[Symbol.split]('abba', { valueOf() { RegExp.prototype.exec = () => null; return 100; } }); print(r.length);
// expect: 1
