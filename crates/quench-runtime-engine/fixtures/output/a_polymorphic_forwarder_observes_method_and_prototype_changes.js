// forms: NoJit

        function run(x) { return this.item.get(x); }
        function via(h, x) { return h.run(x); }
        const p = {get(x) { return this.x + x; }};
        const q = {get(x) { return this.y - x; }};
        const a = Object.assign(Object.create(p), {x: 7});
        const b = Object.assign(Object.create(q), {y: 13});
        const h = {run, item: a};
        let total = 0;
        for (let i = 0; i < 1000; i++) {
            h.item = (i & 1) ? b : a;
            total += via(h, 2);
        }
        print(total);
        q.get = function (x) { return this.y * x; };
        print(via(h, 2));
        let reads = 0;
        Object.defineProperty(q, 'get', {get() { reads++; return p.get; }});
        b.x = 11;
        print(via(h, 2)); print(reads);
        Object.setPrototypeOf(b, {get() { throw 'changed'; }});
        try { via(h, 2); } catch (e) { print(e); }
    
// expect: 10000
// expect: 26
// expect: 13
// expect: 1
// expect: changed
