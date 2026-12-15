// forms: Specialized

        function store(a, n) { for (let i = 0; i < n; ++i) a[i] = true; }
        function strict(a, n) { 'use strict'; for (let i = 0; i < n; ++i) a[i] = false; }
        const target = {};
        let count = 0, refused = 0;
        const proxy = new Proxy(target, { set(t, k, v, r) {
            if (t !== target || r !== proxy || typeof k !== 'string') throw Error('receiver');
            if (!v) { refused++; return false; }
            count++;
            return true;
        }});
        store(proxy, 1500);
        proxy['17'] = true;
        try { strict(proxy, 2); } catch (e) { print(e.name); }
        print([count, refused, Object.keys(target).length, String(proxy[0])].join(','));
        const forwarded = [];
        store(new Proxy(forwarded, {}), 5);
        print([forwarded.length, forwarded[0], forwarded[4]].join(','));
    
// expect: TypeError
// expect: 1501,1,0,undefined
// expect: 5,true,true
