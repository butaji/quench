
            var events = [];
            var like = {};
            Object.defineProperty(like, Symbol.match, {get: function() { events.push('match'); return true; }});
            Object.defineProperty(like, 'source', {get: function() { events.push('source'); return {toString: function() { events.push('source coercion'); return 'a'; }}; }});
            Object.defineProperty(like, 'flags', {get: function() { events.push('flags'); return {toString: function() { events.push('flags coercion'); return 'g'; }}; }});
            var target = new Proxy(function() {}, {get: function(t, key) { if (key === 'prototype') events.push('prototype'); return Reflect.get(t, key); }});
            var result = Reflect.construct(RegExp, [like], target);
            print(events.join(','));
            print(result.source);
            print(result.flags);
            
// expect: match,source,flags,prototype,source coercion,flags coercion
// expect: undefined
// expect: undefined
