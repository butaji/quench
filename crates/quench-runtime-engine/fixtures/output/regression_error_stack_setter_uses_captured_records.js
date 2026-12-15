
            print(Object.getOwnPropertyDescriptor(Error.prototype, 'stack') === undefined);
            var target = new Error('original');
            var setter = Object.getOwnPropertyDescriptor(target, 'stack').set;
            var reads = 0;
            Object.defineProperty(globalThis, 'Error', {get() {reads++; $262.gc(); throw 'replaced Error';}, configurable:true});
            print(setter.call(target, 'saved') === undefined);
            $262.gc(); print(target.stack);
            var d = Object.getOwnPropertyDescriptor(target, 'stack');
            print(typeof d.get); print(typeof d.set); print(d.enumerable); print(d.configurable);
            setter.call(target, 1); print(target.stack); print(reads);
            
// expect: true
// expect: true
// expect: saved
// expect: function
// expect: function
// expect: false
// expect: true
// expect: 1
// expect: 0
