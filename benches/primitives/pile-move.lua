local piles, moved

local function push(disk, pile)
  local top = piles[pile]
  if top and disk.size >= top.size then error("size") end
  disk.next = top
  piles[pile] = disk
end

local function pop(pile)
  local top = piles[pile]
  if not top then error("none") end
  piles[pile] = top.next
  top.next = nil
  return top
end

local function move(disks, from, to)
  if disks == 1 then
    push(pop(from), to)
    moved = moved + 1
    return
  end
  local other = 6 - from - to
  move(disks - 1, from, other)
  push(pop(from), to)
  moved = moved + 1
  move(disks - 1, other, to)
end

local sum = 0
for r = 1, tonumber(arg[1]) do
  piles = {}
  for size = 13, 1, -1 do push({size = size}, 1) end
  moved = 0
  move(13, 1, 2)
  sum = sum + moved
end
print(sum)
