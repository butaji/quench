local P = setmetatable({}, {__tostring = function() return "P-object" end, __name = "P"})
print(tostring(P), P)
print(tostring(nil), tostring(true), tostring(12), tostring(1.5))
