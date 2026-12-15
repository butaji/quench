
            function Base(a,b,c) { this.args = Array.from(arguments); }
            class Derived extends Base {}
            class Further extends Derived {}
            class Bytes extends Uint8Array {}
            class List extends Array {}
            for (const C of [Derived,Further,Bytes,List]) {
                const d=Object.getOwnPropertyDescriptor(C,'length');
                print([C.length,d.writable,d.enumerable,d.configurable].join(','));
            }
            const value=new Further(1,2,3);
            print(value.args.join(','));
            print(value instanceof Derived && value instanceof Base);
            print(new Bytes([1,2,3]).join(','));
            print(new List('a','b').join(','));
            
// expect: 0,false,false,true
// expect: 0,false,false,true
// expect: 0,false,false,true
// expect: 0,false,false,true
// expect: 1,2,3
// expect: true
// expect: 1,2,3
// expect: a,b
