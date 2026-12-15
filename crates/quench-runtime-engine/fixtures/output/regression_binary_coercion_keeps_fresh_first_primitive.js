
            function pair(bigint) {return [
                {[Symbol.toPrimitive](hint) {return bigint?BigInt(42):String.fromCharCode(97,98);}},
                {[Symbol.toPrimitive](hint) {$262.gc();return bigint?BigInt(7):String.fromCharCode(99);}}
            ];}
            for (var bigint of [false,true]) {
                var values=pair(bigint);print(values[0]<values[1]);
                values=pair(bigint);print(values[0]<=values[1]);
                values=pair(bigint);print(values[0]>values[1]);
                values=pair(bigint);print(values[0]>=values[1]);
                values=pair(bigint);print(values[0]+values[1]);
            }
            function left() {return {[Symbol.toPrimitive]() {return BigInt(42);}};}
            function right() {return {[Symbol.toPrimitive]() {$262.gc();return BigInt(7);}};}
            print(left()-right());print(left()*right());print(left()/right());print(left()%right());
            print(left()|right());print(left()^right());print(left()&right());print(left()<<right());print(left()>>right());
            print(String.fromCharCode(97,98)=={[Symbol.toPrimitive]() {$262.gc();return String.fromCharCode(97,99);}});
            print({[Symbol.toPrimitive]() {$262.gc();return BigInt(43);}}==BigInt(42));
            function symbol() {return {[Symbol.toPrimitive]() {return Symbol('fresh');}};}
            try {print(symbol()<right());}catch(error) {print(error instanceof TypeError);}
            try {print(symbol()+right());}catch(error) {print(error instanceof TypeError);}
            print(left()+{[Symbol.toPrimitive]() {$262.gc();return String.fromCharCode(55);}});
            print(left()**right());

// expect: true
// expect: true
// expect: false
// expect: false
// expect: abc
// expect: false
// expect: false
// expect: true
// expect: true
// expect: 49
// expect: 35
// expect: 294
// expect: 6
// expect: 0
// expect: 47
// expect: 45
// expect: 2
// expect: 5376
// expect: 0
// expect: false
// expect: false
// expect: true
// expect: true
// expect: 427
// expect: 230539333248
