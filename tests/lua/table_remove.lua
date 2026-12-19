-- table.remove: the default (last) and positional forms.
local function res(ok, e)
  if type(e) == "string" then e = e:gsub("^[^:]*:%d+: ", "") end
  return ok, e
end
local t = {1, 2, 3, 4}
print(table.remove(t), #t)
print(table.remove(t, 1), table.concat(t, ","))
print(table.remove(t, #t + 1), #t)
print(table.remove({}), table.remove({}, 0))
print(res(pcall(function() return table.remove({1, 2}, 5) end)))
print(res(pcall(function() return table.remove(nil) end)))
local u = {[0] = "zero"}
print(table.remove(u, 0), u[0])
local s = {"a", "b", "c"}
print(table.remove(s, 2), table.concat(s, ""))
