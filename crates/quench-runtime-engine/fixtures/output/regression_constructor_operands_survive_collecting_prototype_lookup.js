
            var result = new (new Proxy(function C(value) {
                $262.gc(); this.answer = value.answer;
            }, {get(target, key, receiver) {
                if (key === 'prototype') {$262.gc(); return {};}
                return Reflect.get(target, key, receiver);
            }}))({answer: 42});
            print(result.answer);
            
// expect: 42
