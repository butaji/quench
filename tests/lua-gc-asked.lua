-- A collection that is asked for happens, also after the finalizer became hot and was compiled.
local made, dead = 0, 0
local mt = { __gc = function() dead = dead + 1 end }
for i = 1, 3000 do setmetatable({}, mt) made = made + 1; collectgarbage() end
assert(made == dead, made - dead .. " finalizers did not run")
print("ok")
assert(collectgarbage("isrunning") == true, "isrunning is a truth value")
