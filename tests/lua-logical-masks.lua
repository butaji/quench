-- Compare literal masks with runtime operands across the tagged integer boundary.
local function check(x, a, b, c, d, e, f)
  assert((x & 0x0000ffffffffffff) == (x & a))
  assert((x | 0xffff000000000000) == (x | b))
  assert((x ~ 0x5555555555555555) == (x ~ c))
  assert((x & 0x0000010000000000) == (x & d))
  assert((x | 0x123456789abcdef0) == (x | e))
  assert(((x & 0xff000000ff000000) == 0) == ((x & f) == 0))
end
for i = 1, 4096 do
  check(i * 0x1020304050607, (1 << 48) - 1, -1 << 48, 0x5555555555555555,
        1 << 40, 0x123456789abcdef0, ~0x00ffffff00ffffff)
end
print("logical masks ok")
