-- AWFY DeltaBlue/Richards/Json primitive: call a method found three __index tables up the inheritance chain.
local rounds = tonumber(arg and arg[1]) or 10000000
local Base = {}
Base.__index = Base
function Base:value() return self.v end
local Mid = setmetatable({}, {__index = Base})
Mid.__index = Mid
local Leaf = setmetatable({}, {__index = Mid})
Leaf.__index = Leaf
local o = setmetatable({v = 3}, Leaf)
local s = 0
for i = 1, rounds do
    s = (s + o:value() + i % 2) % 1000000007
end
print(s)
