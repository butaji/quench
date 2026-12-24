-- Compiled code answers a field that is empty from what it learned about the metatable, until a write changes that metatable.
local function main()
  local C, log = {}, {}
  C.__index = C
  local function get(o) return o.next end
  local function put(o, v) o.next = v end
  local a, n, start = setmetatable({ next = 1 }, C), 0, os.clock()
  repeat
    for i = 1, 2000 do
      put(a, nil) if get(a) == nil then n = n + 1 end
      put(a, i) if get(a) == i then n = n + 1 end
    end
    assert(n % 4000 == 0)
  until os.clock() - start > 0.5
  put(a, nil)
  C.next = "class" assert(get(a) == "class")
  C.next = nil assert(get(a) == nil)
  C.__newindex = function(_, k, v) log[#log + 1] = k .. "=" .. v end
  put(a, 7) assert(get(a) == nil and log[1] == "next=7")
  C.__newindex = nil
  put(a, 8) assert(get(a) == 8 and #log == 1)
  put(a, nil)
  setmetatable(a, { __index = function(_, k) return k .. "?" end }) assert(get(a) == "next?")
  put(a, 9) assert(get(a) == 9)
  put(a, nil) setmetatable(a, nil) assert(get(a) == nil)
  put(a, 10) assert(get(a) == 10)
  assert(get("text") == nil)
  for _, v in ipairs { 1, 2.5, true, print, coroutine.create(print), 2 ^ 53, math.maxinteger } do
    assert(not pcall(get, v) and not pcall(put, v, 1))
  end
  print("ok")
end
main()
