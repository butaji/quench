// forms: NoJit

        const proto = {field: 7};
        const twin = {field: 11};
        const inherited = Object.create(proto);
        function sum(obj) {
            let s = 0;
            for (let i = 0; i < 500; i++) {
                const x = obj.field;
                s += x;
            }
            return s;
        }
        function warm(o) { return o.field; }
        for (let i = 0; i < 500; i++) warm(inherited);
        print(sum(proto));
        print(sum(twin));
        proto.field = 5;
        print(sum(proto));
        let hits = 0;
        Object.defineProperty(proto, "field", {
            get() { hits++; return this === proto ? 2 : 3; }
        });
        print(sum(proto));
        print(sum(inherited));
        print(hits);
    
// expect: 3500
// expect: 5500
// expect: 2500
// expect: 1000
// expect: 1500
// expect: 1000
