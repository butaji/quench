
            var other = $262.createRealm().global;
            other.eval('var intrinsic = RegExp; RegExp = null; var expression = /a/g;');
            print(Object.getPrototypeOf(other.expression) === other.intrinsic.prototype);
            print(other.expression.toString());
            print(other.expression.test('a'));
            var descriptor = Object.getOwnPropertyDescriptor(other.intrinsic, 'prototype');
            print(descriptor.writable);
            print(descriptor.enumerable);
            print(descriptor.configurable);
            
// expect: true
// expect: /a/g
// expect: true
// expect: false
// expect: false
// expect: false
