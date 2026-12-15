// forms: Specialized
// Warm an arena-backed plan, replace the initializer, then warm an inline plan.

(function () {
    function Box() { this.initialize.apply(this, arguments); }
    Box.prototype.initialize = function(x) { this.a = x; this.b = 7; this.c = x + 1; };
    function make() {
        var result;
        for (var i = 0; i < 3000; ++i) result = new Box(i);
        print(JSON.stringify(result));
    }
    make();
    Box.prototype.initialize = function(x) { this.d = x; };
    make();
})();
// expect: {"a":2999,"b":7,"c":3000}
// expect: {"d":2999}
