local N=500 local s,x="",string.rep("x",4096) for i=1,N do s=s..x end print(#s==4096*N and "ok" or "bad")
