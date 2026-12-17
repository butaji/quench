-- Method calls through two metatable steps (receiver -> class -> base -> root) through a call site
-- whose way was filled: every change along the chain must be seen by the next call of the site.
local function show(label, ...)
  local out = {}
  for i = 1, select('#', ...) do out[i] = tostring((select(i, ...))) end
  print(label, table.concat(out, " "))
end

local Root = {}
Root.__index = Root
function Root.who(self) return "root" end
local Base = setmetatable({}, {__index = Root})
Base.__index = Base
local Cls = setmetatable({}, {__index = Base})
Cls.__index = Cls
local function call(o) return o:who() end

local objs = {}
for i = 1, 4 do objs[i] = setmetatable({id = i}, Cls) end
for _, o in ipairs(objs) do show("deep", call(o)) end
Base.who = function(self) return "base" end
show("base shadows root", call(objs[1]), call(objs[2]))
Cls.who = function(self) return "cls" end
show("cls shadows base", call(objs[3]))
Cls.who = nil
show("cls removed", call(objs[4]))
Base.who = nil
show("base removed", call(objs[1]))
Root.who = function(self) return "root again" end
show("root again", call(objs[2]))

-- A metatable's __index replaced at the middle level.
local Other = {who = function(self) return "other" end}
setmetatable(Base, {__index = Other})
show("mid mt swapped", call(objs[3]))
getmetatable(Base).__index = Root
show("mid __index back", call(objs[3]))
getmetatable(Base).__index = nil
show("mid __index nil", (pcall(call, objs[3])))
getmetatable(Base).__index = Other
show("mid __index other", call(objs[1]))

-- The receiver's own metatable swapped to one with another class.
local Alt = {who = function(self) return "alt" end}
setmetatable(objs[2], {__index = Alt})
show("receiver swapped", call(objs[2]), call(objs[3]))
objs[2].who = function(self) return "own" end
show("own method", call(objs[2]))
objs[2].who = nil
show("own method gone", call(objs[2]))

-- The class of a call site changes between objects of several kinds (ways may collide).
local kinds = {}
for i = 1, 9 do
  local K = {}
  K.__index = K
  K.tag = function(self) return "k" .. i end
  kinds[i] = setmetatable({}, K)
end
for pass = 1, 2 do
  local parts = {}
  for i = 1, 9 do parts[i] = kinds[i]:tag() end
  show("kinds " .. pass, table.concat(parts, ","))
end
