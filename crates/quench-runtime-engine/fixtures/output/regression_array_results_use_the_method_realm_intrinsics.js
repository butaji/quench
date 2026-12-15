
                var other = $262.createRealm().global;
                var Original = Array, Foreign = other.Array;
                print(Array.isArray(Foreign.prototype));
                print(Object.getOwnPropertyDescriptor(Foreign.prototype, 'length').configurable);
                for (var name of ['with', 'toReversed', 'toSorted', 'toSpliced']) {
                    var result = name === 'with' ? Foreign.prototype[name].call([3, 1, 2], 1, 9) :
                        name === 'toSpliced' ? Foreign.prototype[name].call([3, 1, 2], 0, 1, 7) :
                        Foreign.prototype[name].call([3, 1, 2]);
                    print(Object.getPrototypeOf(result) === Foreign.prototype);
                    print(result instanceof Original); print(result.join(','));
                }
                var foreign = Foreign(1, 2, 3);
                print(Object.getPrototypeOf(Original.prototype.map.call(foreign, x => x)) === Original.prototype);
                print(Object.getPrototypeOf(Foreign.prototype.map.call([1, 2], x => x)) === Foreign.prototype);
                foreign.constructor = undefined;
                print(Object.getPrototypeOf(Foreign.prototype.slice.call(foreign)) === Foreign.prototype);
                var species = {}; species[Symbol.species] = Foreign;
                var input = [1, 2]; input.constructor = species;
                print(Object.getPrototypeOf(input.map(x => x)) === Foreign.prototype);
                other.eval('function arrays(...args) { return [[1, 2], args]; }');
                var views = other.arrays(3);
                print(Object.getPrototypeOf(views) === Foreign.prototype);
                print(Object.getPrototypeOf(views[0]) === Foreign.prototype);
                print(Object.getPrototypeOf(views[1]) === Foreign.prototype);
                other.Array = {get prototype() {throw new Error('mutable global Array consulted');}};
                print(Object.getPrototypeOf(Foreign.prototype.with.call([1], 0, 2)) === Foreign.prototype);
                print(Object.getPrototypeOf(Foreign.prototype.slice.call({0: 1, length: 1})) === Foreign.prototype);
                $262.gc(); print(foreign.length);
            
// expect: true
// expect: false
// expect: true
// expect: false
// expect: 3,9,2
// expect: true
// expect: false
// expect: 2,1,3
// expect: true
// expect: false
// expect: 1,2,3
// expect: true
// expect: false
// expect: 7,1,2
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 3
