var method = (function () {
    function C() {}
    C.prototype.read = function () { return 42; };
    return C.prototype.read;
})();
function invoke() { return method(); }
console.log(invoke());
