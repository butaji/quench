
                var events = [];
                var source = {
                    get [Symbol.iterator]() {events.push('iterator'); return undefined;},
                    get length() {events.push('length'); return {valueOf() {events.push('convert'); return 2.9;}};},
                    get 0() {events.push('get:0'); return 4;},
                    get 1() {events.push('get:1'); return 5;}
                };
                function Target(length) {
                    events.push('construct:' + arguments.length + ':' + length);
                    return new Proxy({}, {
                        defineProperty(target, key, descriptor) {
                            events.push('define:' + key + ':' + descriptor.value);
                            return Reflect.defineProperty(target, key, descriptor);
                        },
                        set(target, key, value) {
                            events.push('set:' + key + ':' + value);
                            target[key] = value; return true;
                        }
                    });
                }
                var result = Array.from.call(Target, source, (value, index) => {
                    events.push('map:' + index); return value * 2;
                });
                print(events.join(',')); print(result.length); print(result[0] + result[1]);
                events = []; Array.from.call(Target, {length: -Infinity}); print(events.join(','));
                var sentinel = {};
                function Stop(length) {print(length); throw sentinel;}
                for (var length of [Infinity, Number.MAX_SAFE_INTEGER + 1]) {
                    try {Array.from.call(Stop, {length});} catch (error) {print(error === sentinel);}
                }
                try {Array.from({length: Infinity});} catch (error) {print(error instanceof RangeError);}
                function Reject() {return new Proxy({}, {set() {return false;}});}
                try {Array.from.call(Reject, {length: 0});} catch (error) {print(error instanceof TypeError);}
                function Throw() {return new Proxy({}, {set() {throw sentinel;}});}
                try {Array.from.call(Throw, {length: 1, 0: 9});} catch (error) {print(error === sentinel);}
                function Fixed() {return Object.defineProperty({}, 'length', {value: 1, writable: false});}
                try {Array.from.call(Fixed, {length: 1, 0: 9});} catch (error) {print(error instanceof TypeError);}
                function Typed(length) {
                    var result = new Uint8Array(length);
                    Object.defineProperty(result, 'length', {set() {throw sentinel;}});
                    return result;
                }
                var typed = Uint8Array.from.call(Typed, {length: 1.9, 0: 260}); print(typed[0]);
            
// expect: iterator,length,convert,construct:1:2,get:0,map:0,define:0:8,get:1,map:1,define:1:10,set:length:2
// expect: 2
// expect: 18
// expect: construct:1:0,set:length:0
// expect: 9007199254740991
// expect: true
// expect: 9007199254740991
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 4
