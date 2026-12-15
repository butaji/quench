// forms: Specialized
function local() { var q = 2; return eval('typeof q'); } print(local()); function declared() { eval('var C = function () { this.a = 1; }'); return eval('new C().a'); } print(declared()); function nested() { return eval("eval('var r = 2;'); typeof r"); } print(nested());
// expect: number
// expect: 1
// expect: number
