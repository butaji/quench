
            var trace = [];
            var source = [1, 2];
            source.constructor = {[Symbol.species]: function() {
                return new Proxy({}, {defineProperty() {trace.push('write'); return false;}});
            }};
            try {
                source.flatMap(value => {trace.push('map' + value); return [value];});
            } catch (error) { print(error instanceof TypeError); }
            print(trace.join(','));
            
// expect: true
// expect: map1,write
