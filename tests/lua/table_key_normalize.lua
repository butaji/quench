local t = {}
t[1.0] = "one"
print(t[1], t[1.0], math.type(next(t)))
t[2^53] = "big"
print(t[2^53 | 0], t[9007199254740992])
t[-0.0] = "zero"
print(t[0], t[0.0])
print(t[nil], pcall(function() t[nil] = 1 end))
