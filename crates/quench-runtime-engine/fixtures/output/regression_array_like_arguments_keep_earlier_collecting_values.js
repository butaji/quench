
            function list() {return {length:{valueOf() {$262.gc(); return 2;}},
                get 0() {return {rank:42};}, get 1() {$262.gc(); return {rank:43};}};}
            function called(first, second) {print(first.rank); print(second.rank);}
            Reflect.apply(called, null, list()); called.apply(null, list());
            var result = Reflect.construct(function(first,second) {this.first=first; this.second=second;}, list());
            print(result.first.rank); print(result.second.rank);
            var events=[];
            var proxy = new Proxy({}, {ownKeys() {return {length:2,
                get 0() {events.push('first'); return 'fresh-' + events.length;},
                get 1() {$262.gc(); events.push('second'); return Symbol('later');}};}});
            var keys=Reflect.ownKeys(proxy);
            print(keys[0]); print(keys[1].description); print(events.join(','));
            
// expect: 42
// expect: 43
// expect: 42
// expect: 43
// expect: 42
// expect: 43
// expect: fresh-1
// expect: later
// expect: first,second
