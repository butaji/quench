local n = 0
local function endless(k) return 1 + endless(k + 1) end
local function pong(k) if k % 2 == 0 then return 1 + pong(k + 1) end return 2 + pong(k + 1) end
local function last() n = n + 1; if n > 2000000 then error("end", 0) end return last() end
local function overflows(f) local ok, e = pcall(f, 1) return not ok and string.match(tostring(e), "stack overflow") end
if not overflows(endless) then error("a function without an exit has to overflow the stack") end
if not overflows(pong) then error("a function without an exit on two ways has to overflow the stack") end
local ok, e = pcall(last)
if e ~= "end" then error("a last call takes no stack: " .. tostring(e)) end
print("ok")
