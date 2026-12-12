-- A class table inherits through `__index`, and an object of it through its class: `obj:twice` is the base's
-- closure, found on the class's prototype chain, so the call's callee is a constant.
local Base = {}
function Base:twice(x) return self:get() * x end

local Sub = {}
setmetatable(Sub, {__index = Base})
function Sub.new(v)
  local obj = {v = v}
  return setmetatable(obj, {__index = Sub})
end
function Sub:get() return self.v end

local o = Sub.new(21)
local s = 0
for _ = 1, 10 do s = s + o:twice(2) end
return s
