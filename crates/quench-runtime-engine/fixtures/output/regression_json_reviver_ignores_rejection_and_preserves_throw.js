
            var value = JSON.parse('{"first":1,"second":2}', function(key,value) {
                if (key === 'first') {delete this.second; Object.preventExtensions(this);}
                $262.gc(); return key === 'second' ? {rank:42} : value;
            });
            print(value.first); print(Object.hasOwn(value,'second'));
            var calls = 0;
            value = JSON.parse('{"first":0,"target":{}}', function(key,value) {
                if (key === 'first') this.target = new Proxy({entry:1}, {defineProperty(object,key,descriptor) {
                    $262.gc(); calls++; print(descriptor.value.rank); return false;
                }});
                return key === 'entry' ? {rank:43} : value;
            });
            print(calls); print(value.target.entry);
            var marker = {rank:44};
            try {JSON.parse('{"first":0,"target":{}}', function(key,value) {
                if (key === 'first') this.target = new Proxy({entry:1}, {defineProperty() {$262.gc(); throw marker;}});
                return value;
            });}
            catch (error) {print(error === marker);}
            
// expect: 1
// expect: false
// expect: 43
// expect: 1
// expect: 1
// expect: true
