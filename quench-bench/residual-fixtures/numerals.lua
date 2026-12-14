local text = arg[1] and "0x10000000000000001" or "0x20000000000000002"
local value = tonumber(text)
if value == 1 then
    print("one")
elseif value == 2 then
    print("two")
else
    print("wrong")
end
