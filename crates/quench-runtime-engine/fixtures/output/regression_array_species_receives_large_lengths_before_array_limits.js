
                var sentinel = {}, events = [];
                function source(length, species) {
                    return new Proxy([], {
                        get(target, key) {
                            if (key === 'length') {events.push('length'); return length;}
                            if (key === 'constructor') {
                                events.push('constructor');
                                return {get [Symbol.species]() {events.push('species'); return species;}};
                            }
                            return target[key];
                        },
                        has() {throw sentinel;}
                    });
                }
                function Stop(length) {events.push('construct:' + length); throw sentinel;}
                for (var method of ['map', 'slice']) {
                    events = [];
                    var input = source({valueOf() {events.push('convert'); return Infinity;}}, Stop);
                    try {Array.prototype[method].call(input, method === 'map' ? x => x : undefined);}
                    catch (error) {print(error === sentinel);}
                    print(events.join(','));
                    events = [];
                    try {Array.prototype[method].call(source(2 ** 32, Stop), method === 'map' ? x => x : undefined);}
                    catch (error) {print(error === sentinel);}
                    print(events.join(','));
                    function ObjectResult(length) {print(length); return {};}
                    try {Array.prototype[method].call(source(Infinity, ObjectResult), method === 'map' ? x => x : undefined);}
                    catch (error) {print(error === sentinel);}
                }
                events = [];
                try {Array.prototype.map.call(source(Infinity, Stop), null);}
                catch (error) {print(error instanceof TypeError);}
                print(events.join(','));
                for (var method of ['map', 'slice']) {
                    try {Array.prototype[method].call({length: Infinity}, method === 'map' ? x => x : undefined);}
                    catch (error) {print(error instanceof RangeError);}
                }
                events = [];
                try {Array.prototype.slice.call(source(Infinity, Stop), Number.MAX_SAFE_INTEGER - 3);}
                catch (error) {print(error === sentinel);}
                print(events.join(','));
            
// expect: true
// expect: length,convert,constructor,species,construct:9007199254740991
// expect: true
// expect: length,constructor,species,construct:4294967296
// expect: 9007199254740991
// expect: true
// expect: true
// expect: length,convert,constructor,species,construct:9007199254740991
// expect: true
// expect: length,constructor,species,construct:4294967296
// expect: 9007199254740991
// expect: true
// expect: true
// expect: length
// expect: true
// expect: true
// expect: true
// expect: length,constructor,species,construct:3
