-- Integer/float/string semantics of arithmetic, equality and ordering.
local maxi = 9223372036854775807
local mini = -9223372036854775807 - 1
print(maxi + 1 == mini, mini - 1 == maxi, maxi * 2)
print(1 == 1, 1 == 1.0, 1 == 2, 1.5 == 1.5, 2 == 2.5)
print(3 == "3", "a" == "a", nil == false, 0 == -0)
print(1 < 2, 2 < 1, 1 < 1.5, 1.5 < 2, 2 <= 2.0, 3 <= 2)
print("a" < "b", "b" <= "a", "abc" < "abd", "" < "a")
print(7 // 2, -7 // 2, 7 // -2, 7.0 // 2, 7 % 3, -7 % 3, 7 % -3, 5.5 % 2)
print(7 / 2, 4 / 2, 3 * 1.0, "10" + 5, "3" * "4", 10 - "2.5")
print(-maxi - 1 == mini, -mini == mini, - (-3))
print(1 // 1.0, 2^10, 10 / 0 == (1/0), -1 / 0 == -(1/0))
print((pcall(function() return 1 < "x" end)))
print((pcall(function() return {} < {} end)))
print((pcall(function() return {} <= 1 end)))
print((pcall(function() return 1 // 0 end)))
print((pcall(function() return nil + 1 end)))
local mt = {__eq = function(a, b) return true end,
  __lt = function(a, b) return true end, __le = function(a, b) return false end,
}
local x, y = setmetatable({}, mt), setmetatable({}, mt)
print(x == y, x ~= y, x < y, x <= y)
local t = {}
print(t == t, t == {}, rawequal(t, t))
local n = 0
for i = 1, 100 do
  if i % 3 == 0 then n = n + i elseif i < 50 then n = n - 1 end
end
print(n)
local f = 0.0
for i = 1, 10 do f = f + i * 0.5 end
print(f, f == 27.5, f > 27, f >= 27.5)
