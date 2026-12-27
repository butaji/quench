require "tests.lib.rest" -- A loop whose bounds and step are known runs in strips of 4096 rounds; the count and the last value are right at the ends of the integers.
local function told(n, last, sum, want) assert(n == want[1] and last == want[2] and sum == want[3], n .. " " .. tostring(last) .. " " .. sum) end
local n, last, sum
n, sum = 0, 0; for i = 1, 4095 do n = n + 1; last = i; sum = sum + i end; told(n, last, sum, {4095, 4095, 8386560})
n, sum = 0, 0; for i = 1, 4096 do n = n + 1; last = i; sum = sum + i end; told(n, last, sum, {4096, 4096, 8390656})
n, sum = 0, 0; for i = 1, 4097 do n = n + 1; last = i; sum = sum + i end; told(n, last, sum, {4097, 4097, 8394753})
n, sum = 0, 0; for i = 0, 12288, 3 do n = n + 1; last = i; sum = sum + i end; told(n, last, sum, {4097, 12288, 25171968})
n, sum = 0, 0; for i = 10000, 1, -1 do n = n + 1; last = i; sum = sum + i end; told(n, last, sum, {10000, 1, 50005000})
n, sum = 0, 0; for i = 9223372036854770000, 9223372036854775807 do n = n + 1; last = i; sum = sum + i % 7 end; assert(n == 5808 and last == math.maxinteger)
n, sum = 0, 0; for i = -9223372036854775807 - 1, -9223372036854770000 do n = n + 1; last = i end; assert(n == 5809 and last == -9223372036854770000)
n, sum = 0, 0; for i = -9223372036854775807 - 1, -9223372036854775800 do n = n + 1; last = i end; assert(n == 9)
n, sum = 0, 0; for i = 1, 9223372036854775807, 4611686018427387904 do n = n + 1; last = i end; assert(n == 2 and last == 4611686018427387905)
n = 0; for i = 1, 100000 do n = n + 1; if i == 70000 then break end end; assert(n == 70000)
n = 0; for i = 1, 20000 do if i % 2 == 0 then goto on end n = n + 1 ::on:: end; assert(n == 10000)
local function scan(a, first, limit)
  local total = 0
  for i = first, limit do
    if a[i] then total = total + i end
  end
  return total
end
local flags = {[-1] = true, [0] = true}
for i = 1, 4097 do flags[i] = true end
flags[4095], flags[4096] = false, nil
local expected = 4097 * 4098 // 2 - 4095 - 4096
assert(scan(flags, 1, 4097) == expected)
assert(scan(flags, -1, 8193) == expected - 1)
assert(scan({}, 1, 4097) == 0)
print("loop strips ok")
