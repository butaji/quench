local n, a, b = select("#", ...), ...
assert(n == 2 and a == "one" and b == "two words", "the main chunk gets its arguments")
assert(#arg == 2 and arg[1] == a and arg[2] == b, "arg holds the arguments")
assert(arg[0]:match("lua%-args%.lua$"), "arg[0] is the script")
print("lua args ok")
