
            var calls = 0;
            var names = ['value', 'writable', 'enumerable', 'configurable', 'get', 'set', 'entry'];
            for (var name of names) {
                var descriptor = Object.create(null);
                descriptor.configurable = true;
                descriptor.set = function() {calls++; $262.gc(); throw {kind:'prototype-hook'};};
                Object.defineProperty(Object.prototype, name, descriptor);
            }
            var result;
            try {result = Object.fromEntries([['entry', {rank:42}], ['entry', {rank:43}]]);}
            finally {for (var name of names) delete Object.prototype[name];}
            print(calls);
            print(result.entry.rank);
            var descriptor = Object.getOwnPropertyDescriptor(result, 'entry');
            print(descriptor.writable && descriptor.enumerable && descriptor.configurable);
            
// expect: 0
// expect: 43
// expect: true
