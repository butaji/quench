local handler = setmetatable({}, {
  __call = function(self, a, b)
    return self.bias + a.x - b, 99
  end
})
handler.bias = 11
local mt = { __add = handler }
local v = setmetatable({ x = 7 }, mt)
print(v + 3)
mt.__add = function(a, b) return a.x - b, 98 end
print(v + 3)
mt.__add = {}
local ok = pcall(function() return v + 3 end)
print(ok)
