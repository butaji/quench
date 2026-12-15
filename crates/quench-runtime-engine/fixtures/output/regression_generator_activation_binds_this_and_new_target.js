
            function Owner() {
                print((() => eval('new.target'))() === Owner);
                this.sync = function* (read = () => new.target) {
                    print(read() === undefined);
                    yield () => [this, new.target, eval('new.target')];
                };
                this.async = async function* (read = () => new.target) {
                    print(read() === undefined);
                    yield () => [this, new.target, eval('new.target')];
                };
            }
            var owner = new Owner();
            var iterator = owner.sync();
            var read = iterator.next().value;
            $262.gc();
            var values = read();
            print(values[0] === owner);
            print(values[1] === undefined);
            print(values[2] === undefined);
            iterator.next();
            print(read()[0] === owner);
            var strict = function* () { 'use strict'; yield () => this; };
            print(strict.call(7).next().value() === 7);
            var asyncIterator = owner.async();
            asyncIterator.next().then(function (result) {
                $262.gc();
                var read = result.value;
                var values = read();
                print(values[0] === owner);
                print(values[1] === undefined);
                print(values[2] === undefined);
                return asyncIterator.next().then(function () {
                    print(read()[0] === owner);
                });
            });
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
