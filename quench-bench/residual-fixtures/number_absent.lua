local text = arg[1] and "0" or "bad"
local value = tonumber(text)
if value == nil then
    print("missing")
else
    print("present")
end
