local globals = _G
local output = globals.optional_writer or print
if optional_feature or arg[1] then
    output("present")
else
    output("missing")
end
