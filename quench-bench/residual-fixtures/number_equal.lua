local text = arg[1] and "0" or "bad"
local value = tonumber(text)
local zero = value == 0
if zero then
    print("zero")
else
    print("missing")
end
