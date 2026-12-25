import random,sys
r=random.Random(int(sys.argv[1])); N=int(sys.argv[2])
nums=["0","1","-1","2","3","7","0.5","-2.5","10","255","1e15","1e300","math.huge","-math.huge","0/0","2^53","-0.0","1e-7","4294967295"]
strs=['""','"a"','"10"','"0x1F"','" 7 "','"héllo"','"1e2"','"abc"','"nan"']
def num(d):
    if d<=0 or r.random()<.25: return "("+r.choice(nums)+")"
    k=r.random()
    if k<.6: return "(%s %s %s)"%(num(d-1),r.choice(["+","-","*","/","//","%","^"]),num(d-1))
    f=r.choice(["math.abs","math.floor","math.ceil","math.sqrt","math.sign","math.round"])
    if k<.75: return "%s(%s)"%(f,num(d-1))
    if k<.85: return "%s(%s, %s)"%(r.choice(["math.max","math.min","math.fmod","math.pow"]),num(d-1),num(d-1))
    if k<.92: return "#(%s)"%st(d-1)
    return "(tonumber(%s) or 3)"%st(d-1)
def st(d):
    if d<=0 or r.random()<.3: return "("+r.choice(strs)+")"
    k=r.random()
    if k<.4: return "(%s .. %s)"%(st(d-1),r.choice([st,num])(d-1))
    if k<.7: return "string.sub(%s, %d, %d)"%(st(d-1),r.randint(-4,5),r.randint(-4,5))
    if k<.85: return "string.rep(%s, %d)"%(st(d-1),r.randint(0,3))
    return "tostring(%s)"%r.choice([num,bo])(d-1)
def bo(d):
    if d<=0: return r.choice(["true","false","nil"])
    k=r.random()
    if k<.5: return "(%s %s %s)"%(num(d-1),r.choice(["<","<=",">",">=","==","~="]),num(d-1))
    if k<.6: return "(%s < %s)"%(st(d-1),st(d-1))
    if k<.8: return "(%s %s %s)"%(bo(d-1),r.choice(["and","or"]),r.choice([bo,num,st])(d-1))
    return "(not %s)"%bo(d-1)
for i in range(N):
    print("print(%d, pcall(function() return %s end))"%(i,r.choice([num,st,bo])(4)))
