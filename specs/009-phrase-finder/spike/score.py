import json, sys, sqlite3, re, statistics
db=sqlite3.connect(sys.argv[2])
POSS=r"\b(my|your|his|her|our|their)\b"; OBJ=r"\b(me|you|him|her|us|them)\b"
def keys(t):
    t=t.lower().strip().rstrip('.!?,;').replace('’',"'")
    c=[t, re.sub(POSS,"one's",t), re.sub(POSS,"someone's",t), re.sub(OBJ,"someone",t), re.sub(OBJ,"something",t)]
    c+= [re.sub(r"^(to|be) ","",x) for x in c]
    return list(dict.fromkeys(c))
def confirm(t):
    for k in keys(t):
        r=db.execute("select e.headword,e.body from keys k join entries e on e.id=k.entry_id where k.key=? and k.kind in (0,1,2) limit 5",(k,)).fetchall()
        for h,b in r:
            tags={tg for s in json.loads(b).get('senses',[]) for tg in s.get('tags',[])}
            return h, sorted(tags & {'idiomatic','informal','formal','slang','colloquial'})
    return None
STOP=set("a an the to of in on at for with and or it is be one's someone's someone something this that".split())
PART=set("up out off over down in on back through away around about along across with into by forward ahead".split())
def confirm2(t):
    c=confirm(t)
    if c: return ('whole',)+c
    w=re.sub(r"[.!?,;]","",t.lower()).split()
    for n in range(len(w)-1,1,-1):
        for i in range(len(w)-n+1):
            seg=w[i:i+n]
            if all(x in STOP for x in seg): continue
            c=confirm(" ".join(seg))
            if c and ('idiomatic' in c[1] or ' ' in c[0]): return ('part',)+c
    return None
def phrasal_ok(t):
    w=[x for x in t.lower().split() if x not in ("something","someone","sth","sb")]
    return 2<=len(w)<=3 and all(x in PART for x in w[1:])
rows=[json.loads(l) for l in open(sys.argv[1])]
ideas=[r for r in rows if r['type']=='idea']; words=[r for r in rows if r['type']=='word']
print('idea secs', [r['secs'] for r in ideas], 'median', statistics.median(r['secs'] for r in ideas), 'tokens', [r['eval_count'] for r in ideas])
tot={}; conf={}; bad=0
for r in ideas:
    try: a=json.loads(r['answer'])['results']
    except Exception as e: bad+=1; print('UNREADABLE',r['q']); continue
    print(f"\n## {r['q']}")
    for x in a:
        k=x['kind']; tot[k]=tot.get(k,0)+1
        c=confirm2(x['text']) if k!='phrasing' else None
        if k=='phrasal_verb' and not phrasal_ok(x['text']): c=('KIND?',)+(c or ())
        if c and c[0]!='KIND?': conf[k]=conf.get(k,0)+1
        print(f"  {k:12} {x['text'][:45]:45} {x['register']:8} {x['meaning'][:50]:50} {'CONF '+str(c) if c else ('-' if k=='phrasing' else 'NOT FOUND')}")
print('\nunreadable', bad, 'per kind', tot, 'confirmed', conf)
if not words: sys.exit()
print('\nword secs', [r['secs'] for r in words])
for r in words:
    a=json.loads(r['answer'])['results']; s=r['q']; w=r['word']; i=s.index(w); pre,post=s[:i],s[i+len(w):]
    ok=[x for x in a if x['sentence'].startswith(pre) and x['sentence'].endswith(post) and x['text'].lower()!=w.lower()]
    print(f"\n## {s} [{w}] kept {len(ok)}/{len(a)}")
    for x in a: print('  ', 'OK ' if x in ok else 'DROP', x['text'], '|', x['register'], '|', x['sentence'])
