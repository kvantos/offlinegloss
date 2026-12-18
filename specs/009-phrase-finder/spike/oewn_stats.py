import gzip, sys, collections, xml.etree.ElementTree as ET
p=sys.argv[1]
W="issue address important help problem use show get make think need start change improve ask big good bad quick explain check support result decide delay concern suggest agree fix focus".split()
entries={}  # (lemma,pos)->[synset ids]
syn_members=collections.defaultdict(list); syn_def={}; syn_ex={}; exempl=collections.Counter(); sense_ex=collections.defaultdict(set)
C=collections.Counter()
for ev,el in ET.iterparse(gzip.open(p)):
    if el.tag=='LexicalEntry':
        lem=el.find('Lemma'); w=lem.get('writtenForm'); pos=lem.get('partOfSpeech')
        C['entries']+=1
        if ' ' in w: C['multiword']+=1
        if ' ' in w and pos=='v': C['multiword_verbs']+=1
        for s in el.findall('Sense'):
            sid=s.get('synset'); entries.setdefault((w,pos),[]).append(sid); syn_members[sid].append(w)
            for r in s.findall('SenseRelation'):
                if r.get('relType')=='exemplifies': exempl[r.get('target')]+=1; sense_ex[sid].add(r.get('target'))
        el.clear()
    elif el.tag=='Synset':
        sid=el.get('id'); d=el.find('Definition'); syn_def[sid]=d.text if d is not None else ''
        syn_ex[sid]=[e.text for e in el.findall('Example')]
        for r in el.findall('SynsetRelation'):
            if r.get('relType')=='exemplifies': exempl[r.get('target')]+=1
        el.clear()
C['synsets']=len(syn_def); C['synsets_multi']=sum(1 for s,m in syn_members.items() if len(set(m))>1)
C['synsets_with_example']=sum(1 for v in syn_ex.values() if v)
print(dict(C))
print('usage domains:',[(syn_members[t][:2],syn_def.get(t,'')[:40],n) for t,n in exempl.most_common(12)])
for w in W:
    out=[];tot=set()
    for pos in 'nvasr':
        for sid in entries.get((w,pos),[]):
            o=[x for x in dict.fromkeys(syn_members[sid]) if x!=w]
            tot|=set(o)
            if o and len(out)<4: out.append(f"{pos}:{'/'.join(o[:4])}")
    print(w, sum(len(entries.get((w,p),[])) for p in 'nvasr'), len(tot), out)
for w in ['give up','look into','kick the bucket','bite the bullet','start over','touch base','in order to','the ball is in your court','break the ice']:
    print(w, [(p,syn_def[s][:50]) for p in 'nvasr' for s in entries.get((w,p),[])][:2])
