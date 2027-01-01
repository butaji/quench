-- What nobody needs any more goes: what a hot loop leaves in the frame before it, and what is told of texts that are gone. A program with a finalizer may recurse as deep as another.
local debug = require "debug"
local function held() collectgarbage() collectgarbage() return collectgarbage("count") end
local first = held()
local t = {} for i = 1, 100000 do t[i] = {} end t = nil
assert(held() < first + 500)
for i = 1, 3000 do assert(load("local a = ... return 'a" .. i .. "'")() == "a" .. i) end
assert(held() < first + 500)
setmetatable({}, {__gc = function() end})
local depth = 0
local function loop(x) depth = depth + 1 return 1 + loop(x) end
local done, why = pcall(loop)
assert(not done and string.find(why, "stack overflow") and depth > 1000)
print("let go")
