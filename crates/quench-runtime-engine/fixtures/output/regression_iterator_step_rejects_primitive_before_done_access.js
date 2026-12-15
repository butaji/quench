
            var reads = 0;
            Object.defineProperty(Number.prototype,'done',{get:function() {reads++;return true;}});
            for (var Consumer of [Map, Set, WeakMap, WeakSet]) {
                var iterator = Iterator.from({next:function() {$262.gc();return 42;}});
                try {new Consumer(iterator); print(false);} catch (error) {print(error instanceof TypeError);}
            }
            print(reads);
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 0
