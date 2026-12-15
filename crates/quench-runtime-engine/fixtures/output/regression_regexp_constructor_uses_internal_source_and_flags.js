
            var expression = /a/g;
            var gets = 0;
            Object.defineProperty(expression, 'source', {get: function() { gets++; return 'wrong'; }});
            Object.defineProperty(expression, 'flags', {get: function() { gets++; return 'i'; }});
            var cloned = new RegExp(expression);
            print(cloned.source);
            print(cloned.flags);
            print(gets);
            
// expect: a
// expect: g
// expect: 0
