local rows, maxs, mins, queens

local function free(r, c) return rows[r] and maxs[c + r] and mins[c - r + 8] end

local function set(r, c, v)
  rows[r] = v
  maxs[c + r] = v
  mins[c - r + 8] = v
end

local function place(c)
  for r = 1, 8 do
    if free(r, c) then
      queens[r] = c
      set(r, c, false)
      if c == 8 then return true end
      if place(c + 1) then return true end
      set(r, c, true)
    end
  end
  return false
end

local sum = 0
for r = 1, tonumber(arg[1]) do
  rows, maxs, mins, queens = {}, {}, {}, {}
  for i = 1, 8 do rows[i] = true queens[i] = -1 end
  for i = 1, 16 do maxs[i] = true mins[i] = true end
  if place(1) then sum = sum + queens[1] end
end
print(sum)
