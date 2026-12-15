
                var object = {value: 90, [Symbol.unscopables]: {value: true}};
                {let value = 11; with (object) {
                    print(value); value = 12; print(value); print(typeof value); print(delete value);
                } print(value);}
                {let value = 21; with (object) {print(value);}}
                {let value = 31; with (object) {
                    {let value = 32; print(value);}
                    print(value);
                }}
                {const value = 41; with (object) {
                    print(value); try {value = 42;} catch (error) {print(error instanceof TypeError);}
                }}
                object[Symbol.unscopables].value = false;
                {const value = 51; with (object) {value = 52; print(value); print(delete value);} print(value);}
                {with (object) {try {print(later);} catch (error) {print(error instanceof ReferenceError);}}
                    let later = 61;}
                object.value = 71; object[Symbol.unscopables].value = true;
                {let value = 72; with (object) {print(eval('value')); eval('value = 73'); print(value);} print(value);}
                {let value = 81; with (object) {
                    function read() {return value;} print(read()); $262.gc(); print(read());
                }}
                {let fill = 33; with (Array.prototype) {print(fill);}}
                var collecting = {callable() {return 0;},
                    get [Symbol.unscopables]() {$262.gc(); return {callable: true};}};
                {let callable = function () {'use strict'; print(this === undefined); return {rank: 91};};
                    with (collecting) {print(callable().rank);}}
            
// expect: 11
// expect: 12
// expect: number
// expect: false
// expect: 12
// expect: 21
// expect: 32
// expect: 31
// expect: 41
// expect: true
// expect: 52
// expect: true
// expect: 51
// expect: true
// expect: 72
// expect: 73
// expect: 73
// expect: 81
// expect: 81
// expect: 33
// expect: true
// expect: 91
