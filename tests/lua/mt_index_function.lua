local log = {}
local t = setmetatable({real = 1}, {__index = function(t, k)
  log[#log + 1] = k
  return k .. "!"
end})
print(t.real, t.fake, t[1], #log, log[1], log[2])
print(rawget(t, "fake"), rawequal(t, t))
