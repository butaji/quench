-- Inline caches specialized to inherited answers revert when a fact they rely on changes.
local Base = {}
function Base.name() return "base" end
local Class = setmetatable({}, {__index = Base})
local function new(x) return setmetatable({x = x}, {__index = Class}) end
local o, p = new(1), new(2)
local function get(t) return t.name() .. ":" .. tostring(t.tag) end
local out = {}
for i = 1, 3 do out[#out + 1] = get(o) end           -- cached through Class to Base
function Base.name() return "base2" end               -- the holder chain changes
out[#out + 1] = get(o)
function Class.name() return "class" end              -- a closer table gains the key
out[#out + 1] = get(p)
o.tag = "own"                                         -- the receiver gains the key's slot
out[#out + 1] = get(o)
o.tag = nil                                           -- set, then unset again
out[#out + 1] = get(o)
Class.tag = "inherited"
out[#out + 1] = get(o)
o.tag = "own2"
out[#out + 1] = get(o) .. get(p)
getmetatable(p).__index = {name = function() return "swapped" end}   -- __index replaced
out[#out + 1] = get(p)
setmetatable(p, nil)
out[#out + 1] = tostring(p.name)
local s = "abc"
out[#out + 1] = s:upper() .. s:len()
print(table.concat(out, " "))
