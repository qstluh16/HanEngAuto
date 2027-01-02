# 대조용 입력 만들기: python inputs.py <결과 파일> <시드>
import random, string, sys
R = random.Random(int(sys.argv[2])); S = '../../src/'
def load(f): return [w for l in open(S + f, encoding='utf-8-sig') if l[0] != '#' for w in l.split()]
en, more, sure, ko, noun = (load(f'words_{x}.txt') for x in ('en', 'en_more', 'en_sure', 'ko', 'noun'))
acro = [w.strip('+-') for w in load('words_acronym.txt')]
josa = '가 이 은 는 을 를 에 의 와 과 도 로 으로 만 에서 한테 랑 까지 부터 처럼 보다 이나 야 요 예요 인데 고 라고 이라고 라는 다 입니다 이라는 했어 하고 하면 해 돼 됐는데 시켜줘 지만 면 라고했어 라는게 들 할 된 네요 같은 때문에 영화 파일 계정 문 축'.split() + noun[:400]
chat = 'ㅋ ㅋㅋ ㅋㅋㅋ ㅎㅎ ㅠㅠ ㅜㅜ ㅡㅡ ㅇㅇ ㅏㅏㅏ ㅇㅈ'.split()
al = string.ascii_lowercase
def any_word(): return R.choice(R.choice((en, more, sure, ko, ko, acro)))
def case(w):
    m = R.randrange(5)
    if m == 0: return w.upper()
    if m == 1: return w[:1].upper() + w[1:]
    if m == 2: n = R.randrange(len(w) + 1); return w[:n].upper() + w[n:]
    if m == 3: return ''.join(c.upper() if R.random() < .3 else c for c in w)
    return w
def mutate(w):
    w = list(w); i = R.randrange(len(w)); m = R.randrange(4)
    if m == 0 and i: w[i - 1], w[i] = w[i], w[i - 1]
    elif m == 1 and len(w) > 1: del w[i]
    elif m == 2: w.insert(i, R.choice(al))
    else: w[i:i + 1] = w[i] * R.randint(2, 4)
    return ''.join(w)
def rnd(): return ''.join(R.choice(al) for _ in range(R.randint(1, 7)))
def token():
    m = R.randrange(9)
    if m == 0: return any_word()
    if m == 1: return case(R.choice(en + acro)) + R.choice(josa)
    if m == 2: return R.choice(acro) + R.choice(josa)
    if m == 3: return R.choice(ko) + R.choice(josa)
    if m == 4: return mutate(any_word())
    if m == 5: return case(any_word())
    if m == 6: return R.choice(ko) + R.choice(acro) + R.choice(josa + [''] * 40)
    if m == 7: return any_word() + R.choice(chat) if R.random() < .6 else R.choice(chat) + any_word()
    return case(rnd())
with open(sys.argv[1], 'w', encoding='utf-8', newline='\n') as f:
    for w in R.sample(en + more, 12000) + sure + acro + ko[:20000]: f.write(f'W {w}\n')
    for _ in range(70000): f.write(f'W {token()}\n')
    for _ in range(12000): f.write(f'X {token()}\n')
    lat = lambda: case(rnd()) if R.random() < .3 else case(R.choice(en + acro)) if R.random() < .6 else R.choice(('dml ro ghl fh dp wja dudghk dydwl tlwms quf wp').split())
    for _ in range(25000): f.write('P ' + ''.join(lat() + R.choice('0123456789~^') * R.randint(1, 2) for _ in range(R.randint(1, 3))) + R.choice(('', lat())) + '\n')
    for _ in range(4000): f.write(f"C {R.choice((lat(), 'don', 'i', 'we', 'can', 'John', 'you'))}'{R.choice(('t', 's', 'm', 're', 've', 'll', 'd', lat()))}\n")
    for _ in range(20000): f.write('S ' + ''.join(token() + R.choice((' ', ' ', ', ', '3', '16', '', '\t', '!?')) for _ in range(R.randint(1, 4))) + '\n')
    for _ in range(20000): f.write('Q ' + ' '.join(lat() if R.random() < .5 else R.choice(('rk', 'go', 'so', 'wp', 'to', 'dd', 'zzz', 'a', 'spa', 'gown', 'I', 'cot', rnd())) for _ in range(R.randint(1, 5))) + '\n')
