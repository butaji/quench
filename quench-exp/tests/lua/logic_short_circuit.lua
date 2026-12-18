local calls = 0
local function t() calls = calls + 1; return true end
local function f() calls = calls + 1; return false end
print(f() and t(), t() or f(), calls)
print(nil or false, false and nil, 0 and "zero is true", "" and 1)
print(not nil, not 0, 1 == 1 and "yes" or "no")
