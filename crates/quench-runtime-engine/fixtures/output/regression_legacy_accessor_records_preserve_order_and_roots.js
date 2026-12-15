
            var reads = 0;
            for (var method of [Object.prototype.__defineGetter__, Object.prototype.__defineSetter__]) {
                try {method.call({}, {toString() {reads++; return 'entry';}}, undefined); print(false);}
                catch (error) {print(error instanceof TypeError);}
                print(method.call(1, {toString() {$262.gc(); return 'entry';}}, function() {}) === undefined);
            }
            print(reads);
            var getter = Object.prototype.__defineGetter__, setter = Object.prototype.__defineSetter__;
            var target = {}, value, keys = [];
            var proxy = new Proxy(target, {defineProperty(object,key,descriptor) {
                keys.push(Object.keys(descriptor).join(',')); $262.gc();
                Object.setPrototypeOf(descriptor,null); return Reflect.defineProperty(object,key,descriptor);
            }});
            Object.defineProperty(Object.prototype, 'value', {configurable:true, get() {$262.gc(); throw 'inherited value';}});
            try {
                getter.call(proxy,'entry',function() {return 42;});
                setter.call(proxy,'entry',function(next) {value = next;});
                print(proxy.entry); proxy.entry = 43; print(value);
            } finally {delete Object.prototype.value;}
            print(keys.join(';'));
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 0
// expect: 42
// expect: 43
// expect: get,enumerable,configurable;set,enumerable,configurable
