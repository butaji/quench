
            var keys = [];
            var object = new Proxy({x: 3}, {
                has(target, key) { keys.push(String(key)); return Reflect.has(target, key); },
                get(target, key, receiver) {
                    if (key === Symbol.unscopables) { $262.gc(); return {}; }
                    return Reflect.get(target, key, receiver);
                }
            });
            var result;
            with (object) { result = x; }
            print(result);
            print(keys.join(','));
            
// expect: 3
// expect: result,x,x
