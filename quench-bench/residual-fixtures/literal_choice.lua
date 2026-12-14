local text = arg[1] and "0x2a" or " 17 "
local n = tonumber(text, nil)
if tonumber(n) == 42 then
  print("hex")
else
  print("decimal")
end
