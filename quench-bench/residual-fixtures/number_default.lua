local text = arg[1] and "0" or "bad"
local value = tonumber(text) or 7
if value == 0 then
    print("zero")
else
    print("seven")
end
