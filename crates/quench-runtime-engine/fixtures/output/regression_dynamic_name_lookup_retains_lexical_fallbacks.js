
                function factory() {
                    var reads = [];
                    for (let i = 0; i < 2; i++) {
                        reads.push(function reader() {
                            eval('0');
                            print(typeof i); print(i); i += 3; print(i);
                            print(delete i); print(reader === eval('reader'));
                            eval('var i = 9'); print(i); i = 10; print(i);
                            print(delete i); print(i);
                        });
                    }
                    return reads;
                }
                var reads = factory(); $262.gc(); reads[0](); reads[1]();
                function immutableFactory() {
                    const fixed = 7;
                    return function () {
                        eval('0'); print(fixed);
                        try { fixed = 8; } catch (error) { print(error.name); }
                        eval('var fixed = 9'); fixed = 10; print(fixed);
                        print(delete fixed); print(fixed);
                    };
                }
                immutableFactory()();
                var self = function self() {
                    eval('0'); print(typeof self);
                    eval('var self = 4'); print(self); self = 5; print(self);
                    print(delete self); print(typeof self);
                };
                self();
                function parameterFactory(value) {
                    return function () {
                        eval('var value = true');
                        print(typeof value); print(value); print(delete value);
                        print(typeof value); print(value);
                    };
                }
                parameterFactory(1)();
            
// expect: number
// expect: 0
// expect: 3
// expect: false
// expect: true
// expect: 9
// expect: 10
// expect: true
// expect: 3
// expect: number
// expect: 1
// expect: 4
// expect: false
// expect: true
// expect: 9
// expect: 10
// expect: true
// expect: 4
// expect: 7
// expect: TypeError
// expect: 10
// expect: true
// expect: 7
// expect: function
// expect: 4
// expect: 5
// expect: true
// expect: function
// expect: boolean
// expect: true
// expect: true
// expect: number
// expect: 1
