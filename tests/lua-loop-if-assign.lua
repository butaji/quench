local function last_and_count(n)
  local last, count, best = 0, 0, -1
  for i = 1, n do
    if i % 3 == 0 then last = i; count = count + 1 end
    if i % 7 == 2 and i > best then best = i elseif i % 11 == 0 then count = count - 1 end
  end
  return last, count, best
end

local function swapped(n)
  local a, b = 1, 2.5
  for i = 1, n do
    if i % 2 == 0 then a, b = b, a end
    if i % 5 == 0 then a = a + 1 end
  end
  return a, b
end

local function captured(n)
  local x, fs = 0, {}
  for i = 1, n do
    if i % 4 == 0 then x = x + i end
    if i % 1000 == 0 then local y = x; fs[#fs + 1] = function() x = x + 1; return y, x end end
  end
  return x, fs
end

local function while_kind(n)
  local s, i, seen = "", 0, nil
  while i < n do
    i = i + 1
    if i == n - 1 then s = "near" elseif i == n then seen = s .. i end
  end
  return s, i, seen
end

for _ = 1, 3 do
  print(last_and_count(20000))
  print(swapped(20001))
  local x, fs = captured(5000)
  print(x, #fs, fs[1](), fs[5]())
  print(while_kind(20000))
end
