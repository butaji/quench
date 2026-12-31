local text = string.rep('{"ab": 12, "c": [true, 3]} ', 400):sub(1, 10000)
local sum = 0
for r = 1, tonumber(arg[1]) do
  local i = 1
  while i <= 10000 do
    local c = text:sub(i, i)
    if c == " " or c == "\n" then
    elseif c >= "0" and c <= "9" then sum = sum + 1
    elseif c == "{" or c == "[" then sum = sum + 2
    end
    i = i + 1
  end
end
print(sum)
