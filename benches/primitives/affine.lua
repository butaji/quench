local links, sum = {}, 0
for i = 0, 63 do
  links[i + 1] = {scale = i % 5 + 1, offset = i + 3, value = 0}
end
for r = 0, tonumber(arg[1]) - 1 do
  local x = sum % 4096
  for i = 1, 64 do
    local p = links[i]
    p.value = (p.scale * x + p.offset) % 4096
    x = p.value
  end
  sum = sum + links[r % 64 + 1].value
end
print(sum)
