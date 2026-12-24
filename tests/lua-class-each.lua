local Base = {}
function Base:kind() return "base" end
function Base:twice() return self.n * 2 end
local Class = setmetatable({}, {__index = Base})
function Class:own() return self.n + 1 end
local function new(n) return setmetatable({n = n}, {__index = Class}) end

local objects = {}
for i = 1, 8 do objects[i] = new(i) end

local function sum(rounds)
  local total = 0
  for r = 1, rounds do
    for i = 1, 8 do
      local o = objects[i]
      total = total + o:own() + o:twice()
      if o:kind() == "base" then total = total + 1 end
    end
  end
  return total
end

print(sum(40000))
function Class:own() return self.n + 100 end
print(sum(1000))
function Base:twice() return 0 end
print(sum(1000))
function Class:kind() return "class" end
print(sum(1000))
getmetatable(objects[3]).__index = {own = function() return 7 end, twice = function() return 5 end, kind = function() return "base" end}
print(sum(1000))
objects[4].own = function() return -1 end
print(sum(1000))
setmetatable(objects[5], {__index = Base})
Base.own = function() return 11 end
print(sum(1000))
getmetatable(objects[6]).__index = function(_, name) return function() return name == "kind" and "base" or 2 end end
print(sum(1000))
setmetatable(Class, nil)
Class.twice = function() return 3 end
print(sum(1000))
