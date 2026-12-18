print(math.type(os.clock()), os.clock() >= 0)
print(math.type(os.time()), os.time() > 1600000000)
print(pcall(os.time, 1))
