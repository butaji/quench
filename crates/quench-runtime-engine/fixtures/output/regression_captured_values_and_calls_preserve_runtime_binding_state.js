
            var captured = 1;
            function read() { return captured; }
            Object.defineProperty(globalThis, 'captured', {
                value: 2
            });
            print(read());
            var target = function () { return 4; };
            function invoke() { return target(); }
            globalThis.target = function () { return 5; };
            print(invoke());
            function lateRead() { return late; }
            try { lateRead(); } catch (error) { print(error.name); }
            const late = 8;
            print(lateRead());
            
// expect: 2
// expect: 5
// expect: ReferenceError
// expect: 8
