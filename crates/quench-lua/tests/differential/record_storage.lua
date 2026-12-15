
        local function read(t)
            local a,b,c,d,e,f
            for i=1,3 do a,b,c,d,e,f=t.a,t.b,t.c,t.d,t.e,t.f end
            return a,b,c,d,e,f
        end
        local t={a=-17,b=19,c=false,d=true,e="five",f=42}
        for i=1,5000 do
            local a,b,c,d,e,f=read(t)
            assert(a==-17 and b==19 and c==false and d and e=="five" and f==42)
        end
        print(read(t))
        t.b=2.5
        print(read(t))
        t.e=nil
        print(read(t))
        t.f={x=1}
        t.a=t.f.x
        print((read(t)))
    