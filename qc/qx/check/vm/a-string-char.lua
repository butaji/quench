local N=1000 local t={} for i=1,N do t[i]=65 end print(#string.char(table.unpack(t))==N and "ok" or "bad")
