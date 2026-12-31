local input = {"first,last,email,city", "no separator", ",a,,,b,,,c,",
               "0123456789abcdef,0123456789abcdef,0123456789abcdef"}
local sum = 0
for r = 0, tonumber(arg[1]) - 1 do
  local out = string.gsub(input[(r % 4) + 1], ",", "")
  sum = sum + #out + string.byte(out, r % #out + 1)
end
print(sum)
