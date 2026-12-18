import gzip, json, sys, collections, xml.etree.ElementTree as ET
wikt, oewn = sys.argv[1], sys.argv[2]
POS={'n':'noun','v':'verb','a':'adj','s':'adj','r':'adv'}
lem=set()
for ev,el in ET.iterparse(gzip.open(oewn)):
    if el.tag=='LexicalEntry':
        l=el.find('Lemma'); lem.add((l.get('writtenForm').lower(),POS[l.get('partOfSpeech')])); el.clear()
MAP={'informal':'informal','colloquial':'informal','slang':'informal','formal':'formal','vulgar':'offensive','offensive':'offensive','derogatory':'offensive','archaic':'dated','obsolete':'dated','dated':'dated'}
regs=collections.defaultdict(list)
for line in gzip.open(wikt,'rt'):
    e=json.loads(line)
    if e.get('lang_code')!='en': continue
    k=(e['word'].lower(),e.get('pos'))
    if k not in lem: continue
    for s in e.get('senses',[]):
        if 'form-of' in s.get('tags',[]) or not s.get('glosses'): continue
        r={MAP[t] for t in s.get('tags',[]) if t in MAP}
        regs[k].append(r)
C=collections.Counter(); ex=collections.defaultdict(list)
for k in lem:
    ss=regs.get(k)
    if not ss: C['not_in_wikt']+=1; continue
    common=set.intersection(*ss)
    if common:
        for r in common: C[r]+=1; len(ex[r])<8 and ex[r].append(k[0])
    else: C['none']+=1
print(len(lem), dict(C)); print(dict(ex))
