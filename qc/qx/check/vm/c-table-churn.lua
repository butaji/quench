local N=50000 local t={} for i=1,N do t[i+0.5]=1 t[i-9.5]=nil end collectgarbage() local kb=collectgarbage("count") print(kb<500 and "ok" or kb)
