
            var foreign = $262.createRealm().global;
            var constructor = foreign.Promise;
            print(constructor !== Promise);
            var prototype = Object.getOwnPropertyDescriptor(constructor, 'prototype');
            print(prototype.writable + ',' + prototype.enumerable + ',' + prototype.configurable);
            var owners = [[constructor, 'resolve', 1], [constructor, 'reject', 1],
                [constructor, 'all', 1], [constructor, 'race', 1], [constructor, 'allSettled', 1],
                [constructor, 'any', 1], [constructor, 'try', 1], [constructor, 'withResolvers', 0],
                [constructor.prototype, 'then', 2], [constructor.prototype, 'catch', 1],
                [constructor.prototype, 'finally', 1]];
            for (var entry of owners) {
                var owner = entry[0], name = entry[1];
                var d = Object.getOwnPropertyDescriptor(owner, name);
                var local = owner === constructor ? Promise : Promise.prototype;
                print(d.value.name === name && d.value.length === entry[2] && d.value !== local[name]
                    && d.writable && !d.enumerable && d.configurable);
            }
            var getter = Object.getOwnPropertyDescriptor(constructor, Symbol.species).get;
            print(getter.call(constructor) === constructor);
            print(constructor.prototype.constructor === constructor);
            print(Object.prototype.toString.call(constructor.prototype));
            try {constructor.any.call({}, []);} catch (error) {print(error instanceof foreign.TypeError);}
            try {constructor.prototype.then.call({});} catch (error) {print(error instanceof foreign.TypeError);}
            $262.gc();
            print(constructor.prototype.then !== Promise.prototype.then);
            
// expect: true
// expect: false,false,false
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
// expect: true
// expect: [object Promise]
// expect: true
// expect: true
// expect: true
