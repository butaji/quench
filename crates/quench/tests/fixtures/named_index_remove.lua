local removed = {__index = {k = 10}}
local detached = setmetatable({}, removed)
assert(detached.k == 10)
removed.__index = nil
print(detached.k == nil, rawget(detached, "k") == nil)
