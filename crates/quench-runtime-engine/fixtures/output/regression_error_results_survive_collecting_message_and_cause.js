
            for (var Constructor of [Error, EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError]) {
                for (var mode of ['call', 'construct']) {
                    var marker = {rank: 7};
                    var message = {toString() {$262.gc(); return 'message';}};
                    var options = {get cause() {$262.gc(); return marker;}};
                    var error = mode === 'call' ? Constructor(message, options) : new Constructor(message, options);
                    print(error.message);
                    print(error.cause === marker);
                    print(Object.getOwnPropertyDescriptor(error, 'message').enumerable);
                }
            }
            var marker = {rank: 8};
            var suppressed = {rank: 9};
            var error = new SuppressedError(marker, suppressed, {toString() {$262.gc(); return 'suppressed';}});
            print(error.message);
            print(error.error === marker);
            print(error.suppressed === suppressed);
            
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: message
// expect: true
// expect: false
// expect: suppressed
// expect: true
// expect: true
