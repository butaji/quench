-- Finalizers run the last marked first, and the rest of them when the program ends, also by an uncaught error or os.exit(code, true).
local ran = {}
local function marked(i) setmetatable({}, { __gc = function() ran[#ran + 1] = i end }) end
for round = 1, 3 do
  ran = {}
  for i = 1, 5 do marked(i) end
  collectgarbage()
  assert(table.concat(ran, " ") == "5 4 3 2 1", "order " .. table.concat(ran, " "))
end
local kept = {}
for i = 1, 4 do kept[i] = setmetatable({}, { __gc = function() ran[#ran + 1] = i end }) end
collectgarbage()
ran, kept = {}, nil
collectgarbage()
assert(table.concat(ran, " ") == "4 3 2 1", "order after a collection " .. table.concat(ran, " "))
first = setmetatable({}, { __gc = function() print(table.concat(ran, " ") == "second" and "lua finalizers ok" or "finalizers in a wrong order") end })
second = setmetatable({}, { __gc = function() ran = { "second" } end })
if arg[1] == "leave" then os.exit(true, true) end
error("stop here")
