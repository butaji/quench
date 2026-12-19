local function make(x)
  local function get() return x end
  local function set(v) x = v end
  return get, set
end
local g, s = make("a")
print(g()); s("b"); print(g())
local t = {}
do local v = 1; t.f = function() v = v * 2; return v end end
print(t.f(), t.f())
