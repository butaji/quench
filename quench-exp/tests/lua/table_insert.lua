-- table.insert: the append form and the positional form, with the argument errors.
local function res(ok, e)
  if type(e) == "string" then e = e:gsub("^[^:]*:%d+: ", "") end
  return ok, e
end
local function msg(e) return (tostring(e):gsub("^[^:]*:%d+: ", "")) end
local t = {}
table.insert(t, "a")
table.insert(t, "b")
table.insert(t, 1, "first")
table.insert(t, 3, "mid")
table.insert(t, #t + 1, "end")
print(table.concat(t, ","), #t)
print(res(pcall(function() return table.insert(t, 0, "x") end)))
print(res(pcall(function() return table.insert(t, 99, "x") end)))
print(res(pcall(function() return table.insert(t, 1, 2, 3) end)))
print(res(pcall(function() return table.insert(t) end)))
print(res(pcall(function() return table.insert(nil, 1) end)))
print(res(pcall(function() return table.insert({}, "x", "y") end)))
local e = {}
table.insert(e, 1, "only")
print(e[1], #e)
