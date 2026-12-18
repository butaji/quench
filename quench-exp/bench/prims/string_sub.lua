-- awfy primitive: x = s:sub(3, 3): a one-character substring of a string
local N = tonumber(arg and arg[1]) or 1000
local s = 'abcdefgh' local x
for i = 1, N do
  x = s:sub(3, 3)
end
print(x)
