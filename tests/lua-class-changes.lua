local Base = {} Base.__index = Base
function Base.new(c, n) return setmetatable({n = n}, c) end
function Base:step(k) return self.n + k end
function Base:name() return "base" end
local Kid = setmetatable({}, Base) Kid.__index = Kid
function Kid:own() return self.n * 2 end
local Other = {} Other.__index = Other
function Other:step(k) return -k end
function Other:own() return 7 end
function Other:name() return "other" end

local function run(o, times)
  local s = 0
  for i = 1, times do s = s + o:step(i) + o:own() + #o:name() end
  return s
end

local o = Base.new(Kid, 3)
print(run(o, 200000))
print(run(o, 200000))
function Base:step(k) return self.n - k end
print("replaced above", run(o, 200000))
function Kid:step(k) return 1 end
print("shadowed by the class", run(o, 200000))
o.step = function(self, k) return 2 end
print("shadowed by the object", run(o, 200000))
o.step = nil
print("object lets go", run(o, 200000))
Kid.step = nil
print("class lets go", run(o, 200000))
setmetatable(o, Other)
print("another class", run(o, 200000))
setmetatable(o, Kid)
Kid.__index = Other
print("another index", run(o, 200000))
Kid.__index = Kid
Base.step = nil
print(pcall(run, o, 10) == false)
Base.step = function(self, k) return k end
print("back", run(o, 200000))
