
            var setter = Object.getOwnPropertyDescriptor(new Error(), 'stack').set;
            var data = {stack:'old'};
            var observed = false;
            var accessor = {set stack(v) {observed = true;}};
            setter.call(data, 'updated'); print(data.stack);
            setter.call(accessor, 'ignored'); print(observed);
            var trace = [];
            var proxy = new Proxy({}, {
                getOwnPropertyDescriptor(t,k) {trace.push('get'); return Reflect.getOwnPropertyDescriptor(t,k);},
                defineProperty(t,k,d) {trace.push('define'); return Reflect.defineProperty(t,k,d);}
            });
            setter.call(proxy, 'ignored'); print(trace.length);
            var foreign = $262.createRealm().global;
            var target = new foreign.Error('foreign');
            var foreignSetter = Object.getOwnPropertyDescriptor(target, 'stack').set;
            Object.defineProperty(foreign, 'Error', {get() {$262.gc(); throw 'foreign Error';}, configurable:true});
            foreignSetter.call(target, 'saved'); $262.gc(); print(target.stack);
            setter.call(target, 'shared'); print(target.stack);
            
// expect: old
// expect: false
// expect: 0
// expect: saved
// expect: shared
