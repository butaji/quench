print(5 & 3, 5 | 3, 5 ~ 3, ~5, 1 << 4, 256 >> 4)
print(0xFF & 0x0F, 3.0 & 1, tonumber("3") | 0, -1 & 0xF)
print(pcall(function() return 1.5 & 1 end))
print(1 << -1, 2 >> -1, 1 << 100)
