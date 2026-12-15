// forms: NoJit

        const parents = [], items = [];
        for (let k = 0; k < 6; k++) {
            const parent = { m() { return this.x + k; } };
            parents.push(parent);
            const item = Object.create(parent);
            item.x = 10;
            items.push(item);
        }
        function read(o) { return o.m(); }
        function round() {
            let sum = 0;
            for (let n = 0; n < 300; n++) {
                for (const item of items) sum += read(item);
            }
            return sum;
        }
        print(round());
        parents[3].m = function () { return 100; };
        print(round());
        let reads = 0;
        Object.defineProperty(parents[1], 'm', {get() { reads++; return parents[0].m; }});
        Object.setPrototypeOf(items[4], parents[3]);
        items[2].m = function () { return -1; };
        print(round());
        print(reads);
    
// expect: 22500
// expect: 48600
// expect: 70200
// expect: 300
