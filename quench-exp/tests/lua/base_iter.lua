-- ipairs, pairs, next and __pairs.
for i, v in ipairs({10, 20, nil, 40}) do print("ipairs", i, v) end
local keys = {}
for k, v in pairs({a = 1, b = 2, c = 3}) do keys[#keys + 1] = k .. "=" .. v end
table.sort(keys)
print(table.concat(keys, " "))
print(next({}))
print(next({5}))
print(pcall(next, {}, "nokey"))
print(pcall(next, nil))
local proxy = setmetatable({}, {__pairs = function(t) return function(_, k)
  if k == nil then return 1, "one" end end, t, nil end})
for k, v in pairs(proxy) do print("__pairs", k, v) end
print(ipairs({}) == ipairs({1}))
local p = setmetatable({}, {__index = function(_, i) if i <= 3 then return i * i end end})
for i, v in ipairs(p) do print("proxy", i, v) end
print(pcall(ipairs))
