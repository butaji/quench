-- error, assert and pcall. Messages drop their "chunk:line: " prefix so the output does not
-- depend on the chunk name.
local function msg(e)
  if type(e) == "string" then return (e:gsub("^[^:]*:%d+: ", "")) end
  return e
end
print(pcall(error, "plain", 0))
print(msg(select(2, pcall(function() error("here") end))))
print(msg(select(2, pcall(function() error("up", 2) end))))
print(select(2, pcall(error, {code = 7})).code)
print(pcall(error))
print(msg(select(2, pcall(function() assert(false) end))))
print(msg(select(2, pcall(function() assert(nil, "custom") end))))
print(select(2, pcall(assert, nil, {})) ~= nil)
print(assert(1, "unused", 3))
print(pcall(assert))
print(pcall(pcall))
print(pcall(function(...) return ... end, 1, nil, 3))
print(msg(select(2, pcall(function() return nil + 1 end))))
print(pcall(error, nil))
print(select("#", pcall(function() end)))
