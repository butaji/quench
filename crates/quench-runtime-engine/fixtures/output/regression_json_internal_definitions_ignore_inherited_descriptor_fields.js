
            var parsed, raw;
            Object.defineProperty(Object.prototype, 'get', {configurable:true, get() {$262.gc(); throw 'inherited descriptor';}});
            try {
                parsed = JSON.parse('{"entry":1}', function(key,value) {$262.gc(); return key === 'entry' ? {rank:42} : value;});
                raw = JSON.rawJSON('43');
            } finally {delete Object.prototype.get;}
            print(parsed.entry.rank); print(raw.rawJSON);
            var descriptor = Object.getOwnPropertyDescriptor(raw,'rawJSON');
            print(descriptor.writable); print(descriptor.enumerable); print(descriptor.configurable);
            print(Object.isFrozen(raw)); print(Object.getPrototypeOf(raw) === null);
            print(Object.keys(raw).join(',')); print(JSON.stringify(raw));
            
// expect: 42
// expect: 43
// expect: false
// expect: true
// expect: false
// expect: true
// expect: true
// expect: rawJSON
// expect: 43
