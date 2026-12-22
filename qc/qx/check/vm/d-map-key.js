let m=new Map;m.set(2**63,1);print([...m.keys()][0]===2**63&&Object.is(0.5-0.5,0)?"ok":"bad")
