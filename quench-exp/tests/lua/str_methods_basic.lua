print(("abc"):upper(), ("ABC"):lower(), ("abc"):len(), ("abc"):reverse())
print(("hello"):sub(2, 4), ("hello"):sub(-3), ("hello"):sub(0), ("hello"):sub(4, 2) == "")
print(("ab"):rep(3, "-"), ("x"):rep(0), ("abc"):byte(1, -1))
print(string.char(72, 105), ("%d items"):format(3))
