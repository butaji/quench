local t={} t[math.maxinteger]=1 t[2^63]=2 print(t[math.maxinteger]==1 and t[2^63]==2 and "ok" or "bad")
