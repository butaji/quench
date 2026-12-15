
            function first(value) {return value['0'];}
            print(first([42]));
            print(first(Object.create([43])));
            print(first(new Uint8Array([44])));
            print(first(Object.create(new Uint8Array([45]))));
            print(first(new String('x')));
            print(first(Object.create(new String('y'))));
            var prototype = {'0': 99};
            var array = []; Object.setPrototypeOf(array, prototype);
            print(first(array)); print(first(array));
            array[0] = 46;
            print(first(array));
            function invalid(value) {return value['-0'];}
            var reads = 0;
            Object.defineProperty(Uint8Array.prototype, '-0', {get() {reads++; return 99;}});
            print(invalid(new Uint8Array([47])));
            print(reads);
            
// expect: 42
// expect: 43
// expect: 44
// expect: 45
// expect: x
// expect: y
// expect: 99
// expect: 99
// expect: 46
// expect: undefined
// expect: 0
