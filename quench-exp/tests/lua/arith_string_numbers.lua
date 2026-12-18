print("10" + 1, "3.0" + 1, "0x10" + 0, " 5 " * 2)
print(math.type("10" + 1), math.type("10" * 1.0), "2" ^ 2)
print(10 .. "", -"2", - -"3")
print(pcall(function() return "abc" + 1 end))
