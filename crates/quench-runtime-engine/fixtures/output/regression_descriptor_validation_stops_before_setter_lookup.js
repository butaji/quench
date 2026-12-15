
            for (var define of [Object.defineProperty, Reflect.defineProperty]) {
                var reads = 0;
                try {define({}, 'answer', {get get() {$262.gc(); return 1;},
                    get set() {reads++; $262.gc(); throw {kind:'setter'};}});}
                catch (error) {print(error instanceof TypeError);}
                print(reads);
            }
            var reads = 0;
            try {Reflect.defineProperty(1, {[Symbol.toPrimitive]() {reads++; throw 'key';}}, {});}
            catch (error) {print(error instanceof TypeError);}
            print(reads);
            
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
