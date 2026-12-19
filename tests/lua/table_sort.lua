-- table.sort: order, comparator, errors and metamethod access, as Lua 5.4 does them.
local t = {5, 2, 9, 1, 5, 6, 0, -3}
table.sort(t)
print(table.concat(t, " "))
table.sort(t, function(a, b) return a > b end)
print(table.concat(t, " "))
local s = {"pear", "apple", "fig", "banana"}
table.sort(s)
print(table.concat(s, ","))
local f = {2.5, 1, 3.0, -1.5}
table.sort(f)
print(table.concat(f, " "))
local one = {7}
table.sort(one)
print(one[1], #one)
local none = {}
table.sort(none)
print(#none)
local rev = {}
for i = 1, 60 do rev[i] = 61 - i end
table.sort(rev)
print(rev[1], rev[30], rev[60])
print(pcall(table.sort, {3, "a", 1}))
print(pcall(table.sort, {1, 2, 3}, 42))
print(pcall(table.sort, {3, 2, 1, 4, 5}, function(a, b) return true end))
print(pcall(table.sort, 7))
local log = {}
local proxy = setmetatable({}, {
  __index = function(_, k) log[#log + 1] = "get" .. k; return ({3, 1, 2})[k] end,
  __newindex = function(_, k, v) log[#log + 1] = "set" .. k .. "=" .. v end,
  __len = function() return 3 end,
})
proxy[1], proxy[2], proxy[3] = 3, 1, 2
table.sort(proxy, function(a, b) return a < b end)
print(table.concat(log, " "))
local calls = {}
local c = {4, 3, 2, 1}
table.sort(c, function(a, b) calls[#calls + 1] = a .. b; return a < b end)
print(table.concat(calls, " "))
