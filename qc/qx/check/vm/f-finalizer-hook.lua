local seen, ran = 0, false
local function make() setmetatable({}, {__gc = function() ran = true end}) end
make()
debug.sethook(function() seen = seen + 1 end, "r")
collectgarbage()
debug.sethook()
assert(ran, "the finalizer ran")
assert(seen == 2, "a hook saw a finalizer return: " .. seen)
print("done")
