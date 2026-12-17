-- Method calls through per-site caches: every change that alters what obj:name() reaches must
-- take effect on the next call.
local Base = {}
Base.__index = Base
function Base.who(self) return "base:" .. self.id end
function Base.tag(self, a, b, c, d) return self.id .. a .. b .. c .. d end

local Derived = setmetatable({}, {__index = Base})
Derived.__index = Derived
function Derived.own(self) return "own:" .. self.id end

local function new(cls, id) return setmetatable({id = id}, cls) end

local objs = {new(Base, 1), new(Derived, 2), new(Base, 3)}
local function calls(list)
  local out = {}
  for _, o in ipairs(list) do out[#out + 1] = o:who() end
  return table.concat(out, " ")
end

-- 1. Repeated calls, then the class method is redefined.
print(calls(objs), calls(objs))
function Base.who(self) return "new:" .. self.id end
print(calls(objs))

-- 2. A method reached through an inherited class, redefined in the middle class, then in the
-- base again.
print(objs[2]:who())
function Derived.who(self) return "mid:" .. self.id end
print(objs[2]:who(), objs[1]:who())
Derived.who = nil
print(objs[2]:who())
function Base.who(self) return "base2:" .. self.id end
print(objs[2]:who())

-- 3. An instance field shadows the class method; removing it restores the class method.
objs[1].who = function(self) return "field:" .. self.id end
print(calls(objs))
objs[1].who = nil
print(calls(objs))

-- 4. The metatable of one object changes, and its __index is redirected.
local Other = {who = function(self) return "other:" .. self.id end}
setmetatable(objs[3], {__index = Other})
print(calls(objs))
local mt = getmetatable(objs[1])
mt.__index = Other
print(objs[1]:who(), objs[2]:who())
mt.__index = Base
print(objs[1]:who())

-- 5. A method added to the class after a failed call is found by the next one.
local Late = {}
Late.__index = Late
local late = setmetatable({id = 9}, Late)
print((pcall(function() return late:later() end)))
function Late.later(self) return "later:" .. self.id end
print(late:later())

-- 6. A function-valued __index is never cached as a table lookup.
local fn_index = setmetatable({id = 7}, {__index = function(t, k) return function(self) return k .. self.id end end})
print(fn_index:dyn(), fn_index:dyn())

-- 7. Several arguments: positional calls, a spread, and a list of values.
local args = {"x", "y", "z", "w"}
print(objs[1]:tag("a", "b", "c", "d"), objs[1]:tag(table.unpack(args)))
function Base.tag(self, ...) return self.id .. select("#", ...) end
print(objs[1]:tag(1, 2, 3, 4), objs[2]:tag())

-- 8. Strings and tables with no metatable at the same site.
local plain = {id = "p", who = function(self) return "plain:" .. self.id end}
local things = {"str", plain, objs[3]}
for _, v in ipairs(things) do
  if type(v) == "table" then print(v:who()) else print((pcall(function() return v:who() end))) end
end
