print("a" < "b", "Z" < "a", "10" < "9", "abc" < "abd", "" < "a")
print("a\0b" < "a\0c", "a" <= "a", "b" >= "a", "x" == "x")
print(pcall(function() return 1 < "2" end))
