
            for (var position of [0, 1]) {
              var buffer = new ArrayBuffer(8);
              var order = [];
              var start = { valueOf: function () {
                order.push('start');
                if (position === 0) { $262.detachArrayBuffer(buffer); $262.gc(); }
                return 1;
              } };
              var end = { valueOf: function () {
                order.push('end');
                if (position === 1) { $262.detachArrayBuffer(buffer); $262.gc(); }
                return 4;
              } };
              buffer.constructor = { [Symbol.species]: function (length) {
                order.push('species'); return new ArrayBuffer(length);
              } };
              try { buffer.slice(start, end); print('returned'); }
              catch (error) { print(error instanceof TypeError); }
              print(order.join(','));
              print(buffer.byteLength);
            }
            var buffer = new ArrayBuffer(3);
            var view = new Uint8Array(buffer);
            view.set([1, 2, 3]);
            buffer.constructor = { [Symbol.species]: function (length) {
              view[0] = 9; $262.gc(); return new ArrayBuffer(length);
            } };
            var start = { valueOf: function () { view[1] = 8; return 0; } };
            print(new Uint8Array(buffer.slice(start)).join(','));
            var buffer = new ArrayBuffer(4, { maxByteLength: 8 });
            new Uint8Array(buffer).set([1, 2, 3, 4]);
            var start = { valueOf: function () { buffer.resize(2); return 0; } };
            print(new Uint8Array(buffer.slice(start)).join(','));
            
// expect: true
// expect: start,end,species
// expect: 0
// expect: true
// expect: start,end,species
// expect: 0
// expect: 9,8,3
// expect: 1,2,0,0
