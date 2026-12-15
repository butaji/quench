
            var marker = {rank:42};
            try {Reflect.defineProperty([], 'length', {value:{valueOf() {$262.gc(); throw marker;}}}); print(false);}
            catch (error) {print(error === marker);}
            try {Reflect.defineProperty([], 'length', {value:-1}); print(false);}
            catch (error) {print(error instanceof RangeError);}
            var frozen = Object.freeze({answer:1});
            print(Reflect.defineProperty(frozen, 'answer', {value:2}));
            print(Reflect.defineProperty(frozen, 'other', {value:2}));
            print(Reflect.defineProperty(new Uint8Array(0), '0', {value:2}));
            
// expect: true
// expect: true
// expect: false
// expect: false
// expect: false
