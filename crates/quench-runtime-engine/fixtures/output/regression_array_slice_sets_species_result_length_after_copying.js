
                var events = [], retained;
                function Species(length) {
                    events.push('construct:' + length);
                    retained = new Proxy({}, {
                        defineProperty(target, key, descriptor) {
                            events.push('define:' + key + ':' + descriptor.value);
                            return Reflect.defineProperty(target, key, descriptor);
                        },
                        set(target, key, value) {
                            events.push('set:' + key + ':' + value);
                            target[key] = value;
                            return true;
                        }
                    });
                    return retained;
                }
                var source = [4, , 6];
                source.constructor = {[Symbol.species]: Species};
                var result = source.slice();
                print(events.join(','));
                print(result === retained); print(result.length); print(1 in result);
                events = []; source.slice(2, 1); print(events.join(','));
                var sentinel = {};
                source.constructor = {[Symbol.species]: function () {
                    return new Proxy({}, {set() {throw sentinel;}});
                }};
                try {source.slice();} catch (error) {print(error === sentinel);}
                source.constructor = {[Symbol.species]: function () {
                    return new Proxy({}, {set() {return false;}});
                }};
                try {source.slice();} catch (error) {print(error instanceof TypeError);}
                source.constructor = {[Symbol.species]: function () {
                    return Object.defineProperty({}, 'length', {value: 3, writable: false});
                }};
                try {source.slice();} catch (error) {print(error instanceof TypeError);}
            
// expect: construct:3,define:0:4,define:2:6,set:length:3
// expect: true
// expect: 3
// expect: false
// expect: construct:0,set:length:0
// expect: true
// expect: true
// expect: true
