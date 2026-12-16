-- A prototype target index must never become a slot of the receiver.
local left, right = {f=21}, {f=42}
local b = setmetatable({n=1}, {__index=right})
local function check(t, expected)
    local value = t.f
    return value == expected
end
local a = {}
a.x = 13
a.y = 14
setmetatable(a, {__index=left})
for i=1,9 do
    if not check(b,42) then print(i) break end
    if not check(a,21) then print(i) break end
    if not check(a,21) then print(i) break end
    if not check(a,21) then print(i) break end
end
print("end")
