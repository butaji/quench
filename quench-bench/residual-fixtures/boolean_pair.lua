local present = false
if arg[1] then present = true end
local missing = present == false
if missing ~= true then
    print("present")
else
    print("missing")
end
