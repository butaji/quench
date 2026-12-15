
        local mt
        mt = {
            __add = function(a, b) return setmetatable({ v = a.v + b.v }, mt) end,
            __sub = function(a, b) return setmetatable({ v = a.v - b.v }, mt) end,
            __mul = function(a, b) return setmetatable({ v = a.v * b.v }, mt) end,
            __div = function(a, b) return setmetatable({ v = a.v / b.v }, mt) end,
            __idiv = function(a, b) return setmetatable({ v = a.v // b.v }, mt) end,
            __mod = function(a, b) return setmetatable({ v = a.v % b.v }, mt) end,
            __pow = function(a, b) return setmetatable({ v = a.v ^ b.v }, mt) end,
            __unm = function(a) return setmetatable({ v = -a.v }, mt) end,
            __band = function(a, b) return setmetatable({ v = a.v & b.v }, mt) end,
            __bor = function(a, b) return setmetatable({ v = a.v | b.v }, mt) end,
            __bxor = function(a, b) return setmetatable({ v = a.v ~ b.v }, mt) end,
            __bnot = function(a) return setmetatable({ v = ~a.v }, mt) end,
            __shl = function(a, b) return setmetatable({ v = a.v << b.v }, mt) end,
            __shr = function(a, b) return setmetatable({ v = a.v >> b.v }, mt) end,
        }
        local function V(x) return setmetatable({ v = x }, mt) end
        print((V(7)+V(3)).v, (V(7)-V(3)).v, (V(7)*V(3)).v, (V(9)/V(2)).v, (V(9)//V(2)).v, (V(9)%V(4)).v, (V(2)^V(5)).v, (-V(6)).v)
        print((V(12)&V(10)).v, (V(12)|V(3)).v, (V(12)~V(5)).v, (~V(0)).v, (V(3)<<V(2)).v, (V(16)>>V(2)).v)
    