function method(n) {
    return function (callback) { callback(); return n; };
}

function install(target, n) { target.read = method(n); }
function skip() {}

function main() {
    class A {}
    class B {}
    install(A.prototype, 1);
    install(B.prototype, 3);
    const a = new A(), b = new B();
    function both(callback) { return 10 * a.read(callback) + b.read(skip); }

    let sum = 0;
    for (let i = 0; i < 12000; ++i) sum += both(skip);
    const active = both(() => install(A.prototype, 2));
    const next = both(skip);
    for (let i = 0; i < 12000; ++i) sum += both(skip);
    let thrown;
    try {
        both(() => { install(A.prototype, 5); throw 7; });
    } catch (error) {
        thrown = error;
    }
    console.log(sum, active, next, thrown, both(skip));
}

main();
