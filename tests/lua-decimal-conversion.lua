require "tests.lib.rest" -- Runtime conversion must agree with literals, including both sides of the signed range.
local function integer(s, want)
  local n = tonumber(s)
  assert(math.type(n) == "integer" and n == want, s)
end
integer(" +000009223372036854775807 ", math.maxinteger)
integer("-0009223372036854775808", math.mininteger)
integer("-0", 0)
for _, s in ipairs({"9223372036854775808", "-9223372036854775809", "18446744073709551616"}) do
  assert(math.type(tonumber(s)) == "float", s)
end
assert(tonumber("1.00000000000000011102230246251565404236316680908203125") == 1.0)
assert(tonumber("1.00000000000000011102230246251565404236316680908203126") == 1.0000000000000002)
assert(tonumber("2.4703282292062327e-324") == 0 and tonumber("2.4703282292062328e-324") == 5e-324)
assert(1 / tonumber("-0.0") == -math.huge)
for _, s in ipairs({"", "-", "+", ".", "1e+", "12a", "1.2.3", "inf", "nan", "1\0002"}) do
  assert(tonumber(s) == nil, s)
end
