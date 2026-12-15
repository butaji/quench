
            var ordinal = 0;
            for (var phase of ['constructor', 'species', 'capability']) {
                for (var rejected of [false, true]) {
                    (function(phase, rejected, index) {
                        var settle;
                        var source = new Promise(function(resolve, reject) {settle = rejected ? reject : resolve;});
                        var value = {rank: index};
                        function effect() {
                            print('effect:' + index); $262.gc(); settle(value);
                            Object.defineProperty(source, 'constructor', {value:Promise, writable:true, configurable:true});
                            source.then(function(actual) {print('inner:' + index + ':' + (actual === value));},
                                function(actual) {print('inner:' + index + ':' + (actual === value));});
                        }
                        if (phase === 'constructor') {
                            Object.defineProperty(source, 'constructor', {get() {effect(); return Promise;}, configurable:true});
                        } else if (phase === 'species') {
                            source.constructor = {get [Symbol.species]() {effect(); return Promise;}};
                        } else {
                            source.constructor = {[Symbol.species]: function(executor) {effect(); return new Promise(executor);}};
                        }
                        source.then(function(actual) {print('outer:' + index + ':' + (actual === value)); return index;},
                            function(actual) {print('outer:' + index + ':' + (actual === value)); return index;})
                            .then(function(actual) {print('next:' + actual);});
                    })(phase, rejected, ordinal++);
                }
            }
            
// expect: effect:0
// expect: effect:1
// expect: effect:2
// expect: effect:3
// expect: effect:4
// expect: effect:5
// expect: inner:0:true
// expect: outer:0:true
// expect: inner:1:true
// expect: outer:1:true
// expect: inner:2:true
// expect: outer:2:true
// expect: inner:3:true
// expect: outer:3:true
// expect: inner:4:true
// expect: outer:4:true
// expect: inner:5:true
// expect: outer:5:true
// expect: next:0
// expect: next:1
// expect: next:2
// expect: next:3
// expect: next:4
// expect: next:5
