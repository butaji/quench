// forms: NoJit

        function forward(f, x) { return f(x); }
        function mk(n) { return function(x) { return (x + n) | 0; }; }
        const receiver = {n: 7, a(x) { return this.n + x; }, b(x) { return this.n - x; }};
        function invoke(o, x) { return o.f(x); }
        function plus(x) { return x + 1; }
        function other(x) { return x >= 0 ? x + 3 : 0; }
        function many(x, y, z, a, b) { return x + y + z + a + b; }
        function spread(f) { return f(1, 2, 3, 4, 5); }
        function strict(f, x) { 'use strict'; return f(x); }
        const fs = [plus, mk(5), other, mk(9)];
        let sum = 0;
        for (let i = 0; i < 20000; i++) {
            receiver.f = i & 1 ? receiver.a : receiver.b;
            sum += forward(fs[i & 3], i) + invoke(receiver, i)
                 + spread(many) + strict(fs[(i + 1) & 3], i);
        }
        print(sum);
        try { forward(() => { throw "ok"; }, 1); } catch (e) { print(e); }
    
// expect: 400610000
// expect: ok
