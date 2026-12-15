
            for (var method of ['flat', 'flatMap']) {
                var trace = [];
                var source = [1, 2];
                source.constructor = {[Symbol.species]: function() {
                    return new Proxy({}, {defineProperty(target, key, descriptor) {
                        trace.push('write' + key);
                        Object.defineProperty(target, key, descriptor);
                        return true;
                    }});
                }};
                Object.defineProperty(source, '0', {get() { trace.push('get0'); return 1; }});
                Object.defineProperty(source, '1', {get() { trace.push('get1'); return 2; }});
                var result = method === 'flat' ? source.flat() : source.flatMap(value => {
                    trace.push('map' + value);
                    return [value];
                });
                print(trace.join(','));
                print(result[0] + ',' + result[1]);
            }
            
// expect: get0,write0,get1,write1
// expect: 1,2
// expect: get0,map1,write0,get1,map2,write1
// expect: 1,2
