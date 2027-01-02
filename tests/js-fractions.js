'use strict';
{ let e = 1; let f = (e) => e <= 2 ? .07 : 3, g = (e) => e?.07:3; console.log(.07, f(1), g(1), g(0), e?.x); }
// A hole beside fractions, counted with, is NaN and not undefined.
{ const q=[1.5,,2.5], at=i=>q[i]*2, t=[.5,.5]; let s=0; for (let i=0;i<3;i++) s+=q[i]; t[1]=q[1]*2; console.log(at(0), at(1), s, t[1], -q[1], q[1]); }
