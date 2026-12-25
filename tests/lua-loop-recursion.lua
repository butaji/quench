-- A loop calls a small function that calls itself: compiled code of the loop makes every one of those calls.
-- Each copy is a new program text, so its loop and its function become hot anew, in either order.
local text = [[
local t = {c = 0}
function t:down(n) self.c = self.c + 1 if n > 0 then self:down(n - 1) end end
local function run(k) for _ = 1, k do t:down(3) end end
for round = 1, 300 do
  t.c = 0
  run(2000)
  assert(t.c == 8000, "round " .. round .. " made " .. t.c .. " calls")
end
]]
for copy = 1, 24 do assert(load(text .. "-- " .. copy))() end
