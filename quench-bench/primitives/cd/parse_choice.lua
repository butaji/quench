local optional
if scriptArgs ~= nil then optional = scriptArgs[1] else optional = arg[1] end
local text = optional and '26' or '24'
print(tonumber(text))
