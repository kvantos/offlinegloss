import gzip, json, sys, collections
p=sys.argv[1]
W="issue address important help problem use show get make think need start change improve ask big good bad quick explain check support result decide delay concern suggest agree fix focus".split()
C=collections.Counter(); tags=collections.Counter(); pos=collections.Counter()
wsyn={w:set() for w in W}; wsenses={w:0 for w in W}; wsenses_syn={w:0 for w in W}
idi=[];samples={}
TAGS={"formal","informal","colloquial","slang","idiomatic","vulgar","derogatory","offensive","archaic","obsolete","rare","dated","figuratively","literary","humorous","euphemistic","British","US"}
for line in gzip.open(p,'rt'):
    e=json.loads(line)
    if e.get('lang_code')!='en': continue
    C['entries']+=1; w=e.get('word',''); ps=e.get('pos'); pos[ps]+=1
    if ' ' in w: C['multiword']+=1
    if ps=='verb' and ' ' in w: C['phrasal_or_multi_verb']+=1
    esyn=len(e.get('synonyms',[]))
    if esyn: C['entry_level_syn_entries']+=1
    anysyn=esyn>0; ex=False; idiom=False
    for s in e.get('senses',[]):
        C['senses']+=1
        st=set(s.get('tags',[]))
        for t in st&TAGS: tags[t]+=1
        if 'idiomatic' in st: idiom=True
        if s.get('synonyms'): C['senses_with_syn']+=1; anysyn=True; C['syn_links']+=len(s['synonyms'])
        if s.get('examples'): C['senses_with_example']+=1
        if w in wsyn:
            wsenses[w]+=1
            if s.get('synonyms'): wsenses_syn[w]+=1
            for y in s.get('synonyms',[]): wsyn[w].add(y.get('word'))
    if w in wsyn:
        for y in e.get('synonyms',[]): wsyn[w].add(y.get('word'))
    if anysyn: C['entries_with_syn']+=1
    if idiom or ps in('phrase','proverb'):
        C['idiom_phrase_proverb']+=1
        if len(idi)<15: idi.append((w,ps))
    if ps=='proverb' and 'proverb' not in samples: samples['proverb']=(w,e['senses'][0].get('glosses'))
    if w=='address' and ps=='verb': samples['address_verb']=[(s.get('glosses'),s.get('tags'),[y['word'] for y in s.get('synonyms',[])],bool(s.get('examples'))) for s in e['senses'][:6]]
print(dict(C)); print(tags.most_common()); print(pos.most_common(25)); print(idi)
for w in W: print(w, wsenses[w], wsenses_syn[w], len(wsyn[w]), sorted(x for x in wsyn[w] if x)[:12])
print(json.dumps(samples,indent=0)[:3000])
