local t = {b = 2, a = 1, c = 3}
local keys = {}
for k in pairs(t) do keys[#keys + 1] = k end
table.sort(keys)
for _, k in ipairs(keys) do io.write(k, "=", t[k], " ") end print()
local n = 0
for k, v in next, {10, 20, 30} do n = n + v end
print(n, next({}), next({5}))
