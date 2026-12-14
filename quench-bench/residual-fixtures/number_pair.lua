local left = tonumber(arg[1] and "0" or "bad")
local right = tonumber(arg[2] and "0" or "bad")
if left == right then
    print("same")
else
    print("different")
end
