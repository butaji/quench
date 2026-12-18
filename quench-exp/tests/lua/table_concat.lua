-- table.concat: separator, range, numbers, and invalid elements.
local function res(ok, e)
  if type(e) == "string" then e = e:gsub("^[^:]*:%d+: ", "") end
  return ok, e
end
local t = {"a", 1, 2.5, "z"}
print(table.concat(t))
print(table.concat(t, "-"))
print(table.concat(t, ", ", 2, 3))
print(table.concat(t, "", 3))
print(table.concat({}, "x"), table.concat({}, "x", 1, 0))
print(table.concat({1, 2, 3}, 0))
print(res(pcall(function() return table.concat({1, {}, 3}) end)))
print(res(pcall(function() return table.concat({1, 2}, "", 1, 3) end)))
print(res(pcall(function() return table.concat({true}) end)))
print(res(pcall(function() return table.concat(nil) end)))
