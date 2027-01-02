//! 핵심 로직 시험 (원본 src/Tests.cs 를 옮김): cargo test
use haneng::core::{caret_math::*, hangul::*, mode_rule::*, *};
use haneng::words;

const SAME: &str = "그대로";

fn show(d: Decision) -> String { if d.is_none() { SAME.into() } else { d.converted } }
/// 한글이 섞여 있으면 자판 키로 (안녕 → dkssud, 쌍자음은 대문자)
fn k(s: &str) -> Vec<Stroke> { strokes(&if s.chars().any(is_hangul_char) { convert_text(s).0 } else { s.to_string() }) }
fn det(level: i32) -> Detector { let mut d = words::new_detector(); d.level = level; d }
/// 문장 흐름 n 에서 친 결과
fn flow(d: &Detector, keys: &str, h: bool, n: i32) -> String { let keys = k(keys); show(d.in_flow(d.decide(&keys, h, None), &keys, h, n)) }

/// "친것=결과" 들을 시험. 결과가 없으면(친것만 있으면) 그대로여야 함. 결과가 . 이면 친 것과 같은 글자로 바뀌어야 함
#[track_caller]
fn all(list: &str, f: impl Fn(&str) -> String) {
    let bad: Vec<String> = list.split_whitespace().filter_map(|t| {
        let (keys, want) = t.split_once('=').unwrap_or((t, SAME));
        let (got, want) = (f(keys), if want == "." { keys } else { want });
        (got != want).then(|| format!("{keys} → {got} (기대 {want})"))
    }).collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn compose_keys() {
    all("dkssudgktpdy=안녕하세요 rkatkgkqslek=감사합니다 ghkdlxld=화이팅 dkswdk=앉아 rt=ㄳ rtk=ㄱ사 Tkfkd=싸랑 dhkd=왕 ehfr=돍 ehfrdl=돍이 ehfrl=돌기 hello=ㅗ디ㅣㅐ zzz=ㅋㅋㅋ rkqt=값 rkqtdl=값이 dmlwk=의자 EO=떄",
        |s| join(&compose(&k(s))));
    assert!(is_common_syllable('가') && !is_common_syllable('똠') && !is_common_syllable('뷁'));
    assert_eq!((to_keys("안녕"), to_keys("값이 왜"), to_keys("Rock"), from_keys("dkssud")), ("dkssud".into(), "rkqtdldho".into(), "rock".into(), "안녕".into()));
    assert_eq!(convert_text("dkssudgktpdy, Rkrk 123!"), ("안녕하세요, 까가 123!".into(), true));
    assert_eq!(convert_text("ㅗ디ㅣㅐ 쑈ㅐ43"), ("hello Tyo43".into(), false));
    assert_eq!((last_syllable_start(&k("rksk")), last_syllable_start(&k("dkss"))), (2, 3));
    assert_eq!(join(&compose_segs(&k("dksk"), Some(&[0, 3]))), "안ㅏ");   // Backspace 뒤 확정된 글자는 안 합쳐짐
    all("dot=앳 Dot=앳 go=해 앳=dot a1=", force_target);
    assert_eq!(force_target(""), "");
}

#[test]
fn english_mode() {
    let d = det(1);
    all("dkssudgktpdy=안녕하세요 rkatkgkqslek=감사합니다 dkssudzzz=안녕ㅋㅋㅋ skrk=나가 Tkfkd=싸랑 hello the go and when work Seoul zzz a \
         dk=아 sp=네 dot rhkd=광 EhadidRnd=똠양꿍 rmfotj=그래서 \
         airk=ai가 appdmfh=app으로 pcdptj=pc에서 sork=내가 tofh=새로 gosms=해는 dkdl=아이 gndp=후에 dmfh=으로 \
         audit dial spent width turkey Antivirus tornado togo=새해 goth=해소 dory=애교 cuTek=쳤다 QLdir=삐약 DKssud=안녕 Hello Then \
         fuck dick sucks gosh rkwk=가자 whgdmsgkfnehlTdjdy=좋은하루됬어요 dlrjtdmsdkwnrlsrkfldjwkddmfdlfdmsrjtdlek=이것은아주긴가리어장을일은것이다 \
         elvrl=딮기 dplus Dplus KIA reddy brody dna siri shanti ann ron rap snich Ziri So Go Shawi Dkssud=안녕 Skrk=나가 Gksrnr=한국 \
         GitHub DirectX AirPods NASA FIFA KBS MBC LG SK GDP LTE EKfk=따라 dKQk=아빠 dLTek=있다 anjdI=뭐야 \
         gg egg jazz buzz sooo tooo whennn yesss noooo hellooo Ann ahhhh TV CSS css wtf vs npx The works goals towns texans ringo fargo longo django \
         bgm apk smtp gpt ai end CSV NFL cls=친", |s| show(d.decide(&k(s), false, None)));
    for w in "수 넌 가 두 중 지 의 인 친 님 최 컵 뭔 뭘 평 봇 팁 넷".split(' ') { assert_eq!(show(d.decide(&k(w), false, None)), w); }
}

#[test]
fn hangul_mode() {
    let d = det(1);
    all("hello=. Hello=. python=. computer=. keyboard=. faker=. if=. was=. html=. btw=. https=. act=. SO=. rap=. snich=. snitch=. british=. smith=. kotlinx=. vietnam=. \
         Ziri=. So=. Go=. Shawi=. GitHub=. DirectX=. AirPods=. NASA=. FIFA=. KBS=. MBC=. LG=. SK=. GDP=. LTE=. yesss=. noooo=. hellooo=. pleaseee=. jazz=. \
         TV=. CSS=. css=. wtf=. vs=. npx=. The=. apk=. smtp=. gpt=. ai=. end=. CSV=. NFL=. BGM=. \
         airk=ai가 apisms=api는 apidms=api은 dmdmfh=dm으로 AIrk=AI가 Reactsms=React는 \
         dkssud zzz bb dd dkssu dkssudd sork gndp dork didml thxdp do dmfh cuTek goTdmf EOans TO QOrh WOfu ROsms TPdy gg thx ehlT ehfr go dot \
         EKfk EHdks dKQk dLTek DOrl anjdI sK gO DD ZZBB BB AC ZZZ BMB THEdkwu Thesms \
         소문이 소문은 애송이 소견이 해준다 쏟는 쏟고 흐를 재간이 랙 노모 교무 랙이 리마는 무민은 \
         믿고 믿을 묻는 해주고 내주고 애교 그래ㅛㅇ 말이ㅑㅇ 사ㅏㄻ이 너ㅜㅁ 안ㅕㅇ 네ㅔ ㅠㅠ모두 좀ㅎㅎ ㅎㅎ제가 \
         해ㅠ 내ㅜ 개ㅡ ㅇㅁㅇ ㅜㅁㅜ ㄴ내 ㅊㄴㅍ 재가 신 눈", |s| show(d.decide(&k(s), true, None)));
    for w in "ㅁㅊ ㅎㄷㄷ ㄷㄷ ㄹㅇ ㅇㅈ ㄱㅅ ㅈㅅ ㅊㅊ ㄴㄴ ㅇㅋ ㅁㅊㄴ ㅇㄱㄹㅇ ㅅㄱ ㄱㄷ".split(' ') {
        assert!(d.decide(&k(w), true, None).is_none() && !d.looks_english_in_context(&k(w)), "{w}");
    }
    let (a, b) = (d.decide(&k("airk"), true, None), d.decide(&k("airk"), false, None));
    assert!(a.mixed && a.same_mode && a.original == "먀가" && a.shown == 2 && b.mixed && !b.same_mode && b.original == "airk" && b.shown == 4);
}

#[test]
fn levels() {
    for lv in 0..3 {
        let d = det(lv);
        all("girls Girls boys games played playing making cities stopped running airing streaming faster quickly dkssudgktpdy=안녕하세요 dkssudzz=안녕ㅋㅋ", |s| show(d.decide(&k(s), false, None)));
        all("elvrl fhfcotm elvmffjtmrldk 빈ㄷ 했ㅇ 했ㄴ 영ㅇ 당ㅅ 정ㅁ 괜ㅊ 약ㅇ 행ㅇ 여깄ㅇ hello=. today=. with=. soda=. alex=. stopped=. used=. week=. daddy=.", |s| show(d.decide(&k(s), true, None)));
        for j in "으로 에는 보다 마다 에서 으로는 에선 이랑 부터 까지 처럼 한테 에게".split(' ') {
            assert!([true, false].iter().all(|&h| !d.decide(&k(j), h, None).mixed), "조사만 친 것을 나눔: {j}");
        }
    }
    all("sp dkssud=안녕", |s| show(det(0).decide(&k(s), false, None)));
    all("kotlinx hello=.", |s| show(det(0).decide(&k(s), true, None)));
    all("dot=앳 fo=래", |s| flow(&det(2), s, false, 3));
    all("zip=. kotlinx=.", |s| show(det(2).decide(&k(s), true, None)));
}

#[test]
fn user_lists() {
    let mut d = det(1);
    d.ignore.add("skrk");
    d.session_ignore.add("rkatk");
    d.force_hangul.add("go");
    d.force_english.add("dot");
    all("skrk rkatk go=해", |s| show(d.decide(&k(s), false, None)));
    all("go dot=.", |s| show(d.decide(&k(s), true, None)));
    d.ignore.add("dot");   // 예외가 우선
    all("dot", |s| show(d.decide(&k(s), true, None)));
    d.terminal = true;
    all("cls rm cp dir sudo dkssud=안녕", |s| show(d.decide(&k(s), false, None)));
    assert!("cls rm cp dir".split(' ').all(|w| !d.looks_korean_in_context(&k(w))));
    assert!(Detector::is_terminal("ConsoleWindowClass") && !Detector::is_terminal("Notepad"));
}

#[test]
fn flip() {
    let d = det(1);
    let f = |s, h, segs| d.flip(&k(s), h, segs).map(|x| (x.converted, x.shown)).unwrap();
    assert_eq!(f("ipad", true, None), ("ipad".into(), 4));
    assert_eq!(f("go", false, None), ("해".into(), 2));
    assert_eq!(f("dkssud", true, None), ("dkssud".into(), 2));
    assert_eq!(f("dksk", true, Some(&[0, 3][..])).1, 2);   // 조각이 있으면 지울 글자 수도 화면 기준
}

#[test]
fn caret() {
    let r = Rect::new;
    assert!(unscaled(27.0, 26.6, 1.75) && !unscaled(47.0, 26.6, 1.75) && unscaled(27.0, 26.6, 1.25) && !unscaled(33.0, 26.6, 1.25));
    let line = |x0: usize, w: usize, top: usize, bot: usize| {   // 13x28 흰 바탕(위아래 여유 4)에 검은 세로선
        let px: Vec<i32> = (0..13 * 28).map(|i| if (x0..x0 + w).contains(&(i % 13)) && (top..bot).contains(&(i / 13)) { 0 } else { 0xFFFFFF }).collect();
        find_line(&px, 13, 28, 4, 6)
    };
    assert_eq!([line(7, 1, 4, 24), line(6, 2, 4, 24), line(5, 1, 4, 24)], [Some((7, 1)), Some((6, 2)), Some((5, 1))]);
    assert_eq!([line(6, 1, 6, 18), line(5, 1, 0, 28), line(3, 1, 4, 24)], [None; 3]);   // 글자 획, 테두리, 먼 선
    assert_eq!(refine(r(488, 154, 1, 28), Some(r(489, 152, 1, 30))).x, 489);
    assert_eq!(refine(r(4653, 848, 1, 20), Some(r(4652, 847, 1, 21))).x, 4653);
    assert_eq!(refine(r(488, 154, 1, 28), Some(r(600, 152, 1, 30))).x, 488);
    assert_eq!(refine(r(488, 154, 1, 28), None).x, 488);
    assert_eq!(stretch(r(13, 1, 1, 28), (4415, 100), 1.25), Rect::ltrb(4431, 101, 4433, 137));
    assert_eq!(stretch(r(13, 1, 1, 28), (4415, 100), 1.0), r(4428, 101, 1, 28));
    assert_eq!([range_x(4610.0, 4612.0, true), range_x(1241.0, 1244.0, true), range_x(1264.0, 1289.0, false), range_x(488.0, 489.0, false)], [4610, 1241, 1289, 488]);
    let e = |from, dt| ease(from, 100.0, dt, 0.045);
    assert!(e(0.0, 0.0) == 0.0 && (e(0.0, 0.016) - e(e(0.0, 0.008), 0.008)).abs() < 0.01 && e(0.0, 0.15) > 95.0 && e(0.0, 0.15) < 100.0);
}

#[test]
fn modes() {
    assert!(!should_learn(0, false, false, 1) && should_learn(0, true, false, 1) && should_learn(0, false, true, 1) && should_learn(1, false, false, -1) && !should_learn(-1, true, true, 1));
    let screen = |t, e, h| from_screen(Some(t), e, h);
    assert_eq!([screen("가 dkssud", "dkssud", "안녕"), screen("abc 안녕", "dkssud", "안녕"), from_screen(None, "r", "ㄱ"), screen("녕", "dkssud", "안녕"), screen("", "r", "ㄱ"), screen("ㅗ디ㅣ", "hello", "ㅗ디ㅣㅐ")], [0, 1, -1, -1, -1, 1]);
    let mut s = "rk 나 ".to_string();
    assert_eq!([take_end(&mut s, "sk ", "나 "), take_end(&mut s, "rk ", "가 "), take_end(&mut s, "a", "ㅁ")], [1, 0, -1]);
    assert!(should_restore(true, true, true, false, 1, 0) && should_restore(true, false, true, false, 1, 0));
    assert!(!should_restore(true, false, false, false, 1, 0) && !should_restore(true, false, true, true, 1, 0) && !should_restore(true, true, true, false, 1, -1) && !should_restore(false, true, true, false, 1, 0));
}

#[test]
fn context() {
    let d = det(1);
    for (w, ko, en) in [("rk", true, false), ("go", true, true), ("the", false, true), ("zzz", true, false), ("bb", true, false), ("gg", false, false), ("dd", true, false), ("rt", true, false)] {
        assert_eq!(d.looks_korean_in_context(&k(w)), ko, "{w}");
        if en { assert!(d.looks_english_in_context(&k(w)), "{w}"); }
    }
    assert!(d.looks_english_in_context(&k("is")) && d.looks_english_in_context(&k("to")) && !d.looks_korean_in_context(&k("tv")));
    for w in "dkssud TO ㅠㅠ모두 좀ㅎㅎ 진짜ㅏㅏㅏ 내가ㅋㅋㅋ".split(' ') { assert!(!d.looks_english_in_context(&k(w)), "{w}"); }
    let count = |s: &str, kind, kb, fl: Option<&[i32]>| d.context_count(&s.split(' ').map(k).collect::<Vec<_>>(), kind, kb, fl);
    let en = |s: &str, kb| count(s, Kind::ToEnglish, kb, None);
    assert_eq!([en("rhdqn go", false), en("go", true), en("so", false), en("wp", false), en("So", false), en("go to", false), en("rhdqn is to", false)], [0, 0, 0, 0, 1, 2, 2]);
    for w in "K S I k u smth mrng Thanx".split(' ') { assert_eq!(en(w, false), 1, "{w}"); }
    for w in "z g b n h m Z N dd ss".split(' ') { assert_eq!(en(w, false), 0, "{w}"); }
    for (s, fl, n) in [("to", &[2][..], 0), ("to", &[0], 1), ("so", &[2], 1), ("to rk", &[2, 2], 1), ("rk sms", &[0, 0], 2), ("to", &[1], 0), ("for", &[1], 0), ("So", &[0], 0), ("For", &[0], 0), ("so", &[1], 1),
                       ("SNS", &[0], 0), ("sns", &[0], 1), ("Sns", &[0], 0), ("gog", &[0], 0), ("digi", &[0], 0), ("rndm", &[0], 0)] {
        assert_eq!(count(s, Kind::ToHangul, false, Some(fl)), n, "{s}");
    }
    assert!(d.ambiguous(&k("go"), true) && !d.ambiguous(&k("K"), true) && d.ambiguous(&k("to"), false) && !d.ambiguous(&k("rk"), false));
    assert!(Detector::all_shift(&k("SNS")) && !Detector::all_shift(&k("Sns")) && !Detector::all_shift(&k("S")));
    let typing = Detector::maybe_typing_korean;
    assert!(typing(&k("glad"), None) && typing(&k("and"), None) && !typing(&k("hello"), None) && !typing(&k("dksk"), Some(&[0, 3])) && typing(&k("dkse"), Some(&[0, 3])));
}

#[test]
fn word_lists() {
    let d = det(1);
    assert!(d.is_english_word("girls") && d.is_english_word("cities") && !d.is_english_word("elvrl") && !d.is_english_word("gksms"));
    let en: std::collections::HashSet<String> = words::english().iter().map(|w| w.to_lowercase()).collect();
    let ko: std::collections::HashSet<String> = words::korean().iter().map(|w| to_keys(w)).collect();
    let clash: Vec<_> = words::community(true).into_iter().filter(|w| en.contains(&to_keys(w))).collect();
    assert!(clash.is_empty(), "커뮤니티 단어장이 영어 단어와 겹침: {clash:?}");
    let sure: Vec<_> = words::sure_english().into_iter().filter(|w| !d.is_english_word(w) || d.korean.contains(&from_keys(w))).collect();
    assert!(sure.is_empty(), "확실한 영어 목록 오류: {sure:?}");
    let acro: Vec<_> = words::acronyms().into_iter().filter(|w| !w.starts_with('-')).map(|w| w.trim_start_matches('+')).filter(|a| !a.starts_with(char::is_uppercase) && *a != "dna" && ko.contains(*a)).collect();
    assert!(acro.is_empty(), "약어와 한국어 단어장이 겹침: {acro:?}");
}

#[test]
fn contraction() {
    let d = det(1);
    let f = |s: &str| { let (a, b) = s.split_once('\'').unwrap(); d.contraction(&k(a), None, &k(b), None) };
    for w in "don't Don't can't won't didn't isn't I'm it's let's I'll we're you've he'd that's John's y'all o'clock".split(' ') { assert_eq!(f(w).expect(w).converted, w); }
    let r = f("don't").unwrap();
    assert_eq!((r.original.as_str(), r.shown), ("애ㅜ'ㅅ", 4));
    for w in "dkssud'dms sork'fk dkssud's go'dy don'dms rk't zz'zz".split(' ') { assert!(f(w).is_none(), "{w}"); }
}

#[test]
fn chat_and_mixed() {
    let d = det(1);
    for w in "내가ㅋㅋㅋ ㅋㅋㅋ내가 내가ㅎㅎ ㅠㅠ왜 하ㅠㅠㅠ 진짜ㅏㅏㅏ 안녕ㅋㅋ 좋ㅎㅎ ㅎㅎ해요 ㅋㅋㅋㅋ ㅠㅠㅠ 쟤가".split(' ') {
        assert_eq!((show(d.decide(&k(w), false, None)), show(d.decide(&k(w), true, None))), (w.to_string(), SAME.to_string()));
    }
    for h in [false, true] {
        all("SNSrk=SNS가 TVfmf=TV를 ADHDwmdtkddmf=ADHD증상을 PCqkd=PC방 Kvkqdmf=K팝을 Adhk=A와 Tomdms=Tom은 Maryrk=Mary가 iPhonedms=iPhone은 GitHubdp=GitHub에 \
             commit했어=. update하고=. test해봐=. merge됐는데=. import시켜줘=. api들=. github지만=. server니까=. pdf파일=. sns계정=. for문=. ui버튼=. x축=. dna검사=.", |s| show(d.decide(&k(s), h, None)));
        all("gamessms=games는 loadingdmf=loading을 appledlfkrh=apple이라고 steamdlfksms=steam이라는 lovefkrhgoTdj=love라고했어 hellofksmsrp=hello라는게 \
             sns를=. aos를=. aos는=. dns가=. vps로=. tps는=. fhd와=. qhd라고=. vhs라는=. cls를=. rnd는=.", |s| flow(&d, s, h, 0));
        for w in "years games trying loading apple claude Today With for guys kids laws fans".split(' ') {
            for j in ["라고", "는", "을", "가"] {
                if j != "라고" && !"guys kids laws fans".contains(w) { continue; }
                let t = format!("{w}{j}");
                assert_eq!(flow(&d, &t, h, if h { -2 } else { 0 }), t);
            }
        }
    }
    assert!(Detector::after_code("라고") && Detector::after_code("로") && !Detector::after_code("해") && !Detector::after_code("나"));
    let mut caps: Vec<Stroke> = b"nasa".iter().map(|&c| Stroke::new(c, false, true)).collect();
    assert!(d.decide(&caps, false, None).is_none());
    caps.extend(k("fkrh"));
    assert_eq!(d.decide(&caps, false, None).converted, "NASA라고");   // Caps Lock 으로 친 것
}

#[test]
fn after_digit() {
    let d = det(1);
    let num = |h| { let d = &d; move |s: &str| show(d.decide_after(None, true, &k(s), h, None)) };
    all("th gb fps kg cm px mb gbfh=gb로 cmd=층 cmddp=층에 vo=패 dnjf=월 Q W E R T O", num(false));
    all("th=. gb=. fps=. kg=. cm=. px=. mb=. gbfh=gb로 cmd rodnjf d=. D=. dfh=d로 dudghk ddudghk=d영화 gWkfl=g짜리 L=. day=. Q W E R T O", num(true));
    assert_eq!(d.decide_after(None, false, &k("th"), false, None).converted, "소");
    assert!(d.decide_after(Some(&k("cap")), false, &k("gown"), false, None).is_none());
    assert_eq!(d.decide_after(None, false, &k("gown"), false, None).converted, "해주");
}

#[test]
fn selection() {
    let d = det(1);
    for (a, b) in [("스크린tit을", "스크린샷을"), ("dkssud 하세요", "안녕 하세요"), ("이건 xptmxm 입니다", "이건 테스트 입니다"), ("github에 dhffla", "github에 올림"), ("dkssud", "안녕"), ("안녕", "dkssud"),
                   ("용량 16gb dlqslek", "용량 16gb 입니다"), ("123 !?", "123 !?")] { assert_eq!(d.convert_selection(a).0, b); }
}

#[test]
fn sentence_flow() {
    let d = det(1);
    let f = |h, n| { let d = &d; move |s: &str| flow(d, s, h, n) };
    for w in "fo th rhe Seh".split(' ') { assert_ne!(flow(&d, w, false, 0), SAME); }
    all("fo th rhe Seh dht vrey avriety", f(false, 2));
    all("dht=옷 snichfkrh=snich라고 foofkrh=foo라고 SKTfkrh=SKT라고", f(false, 1));
    all("안녕=. 네=. 왜=. 내가=. 나도=. 있는=. 듣고=. 좋아=. 떡볶이=. 메롱=. 했어=. 감사합니다=. ㅋㅋㅋㅋ=. ㅠㅠㅠ=. 내가ㅋㅋㅋ=. Cfmf=C를", f(false, 3));
    all("hello=. yesss=. KBS=. github=. snich=.", f(true, -5));
    all("mrsms tvfmf=tv를 cdfmf=cd를", f(true, -1));
    assert_eq!(flow(&d, "mrsms", true, 0), "mr는");
    assert_eq!(["want", "to", "thsi"].map(|w| d.language_of(&k(w), false)), [1, 0, 0]);
    assert_eq!(["dkssud", "mr"].map(|w| d.language_of(&k(w), true)), [-1, 0]);
    assert_eq!([(2, 1), (2, -1), (-2, 1), (-2, 0)].map(|(a, b)| Detector::next_flow(a, b)), [3, -1, 1, -2]);
    all("cg=. CG=. tv=. gta=. dvd=. cgrk=cg가 CGrk=CG가 sfdudghk=sf영화 cgEoansdp=cg때문에 SFdudghk=SF영화 TVvks=TV판 EBSdptj=EBS에서 PSfh=PS로 AOS=. asfmf=as를 mtkdlwm=m사이즈 brmqdudghk=b급영화 \
         psrk hdwjs tvdj cc mb ebs xl vod aos ihop=. nasdaq=. thanx=. smth=. vlog=. fab=. FDA=. hni csms angus dock \
         nofkrh=no라고 hifkrh=hi라고 myfkrh=my라고 waphrqnxj anjwfkrh 해라고 내라고 말라고 달라고 이라고 하라고 뭐라고 사라는 \
         K=. I=. C=. A=. OO=. OOO=. Aiyah=. roadmap=. siri=. nfl=. rgb=. shi=. OOOrl=OOO기 ㅗㅜㅑ ㅋ ㅎ ㅠ ㅜ ㅏ ㅇㅈ ㅋㅋㅋ ㅡㅡ 히야 그에게 해민이 Z G B N Q ZZZ BB \
         Mckddlssp=M창인네 Mckd=M창 Xrkxdms=X같은 Drmq=D급 Sfkdls=S라인 ABgud=AB형 FBIsi=FBI냐 zpdlqmfTVdptj=케이블TV에서 rhwjsRPG=고전RPG rpdlacgfh=게임cg로 snssms=sns는 Hahfkrh=Hah라고 Then=. Work=. SV=. tvekzb=tv다큐", f(true, -2));
    all("ㅗㅜㅑ ㅋ ㅎ ㅠ ㅜ ㅏ ㅇㅈ ㅋㅋㅋ ㅡㅡ 히야 그에게 해민이 anjGO ajrdjD Rudy roz aksemfeksrlg dlTRjems Ehsms Qhddmf Qhddlfkd Tpsdms Sns WKD DO EO ZZZZ SNS=. QHD=. VPS=. GOG=. EP=. \
         눈가 눈은 센가 친가 맨을 롱은 낫는 신는 든가 한가 국가", f(true, 0));
    all("newark sandisk scaredy wikileaks minsk saleh hayek neologisms gandy selkirk Falkirk OOsms=OO는 OO Magadlfksms=Maga이라는 \
         Xrkxdms=X같은 zpdlqmfTVdptj=케이블TV에서 ABgud=AB형 skamm=남ㅡㅡ Geo Neo Jane Hahaha Then comm qualcomm \
         해라고=. 내라고=. 말라고=. 달라고=. 이라고=. 하라고=. 뭐라고=. 사라는=. 눈가=. 눈은=. 센가=. 친가=. 맨을=. 롱은=. 낫는=. 신는=. 든가=. 한가=. 국가=. \
         snsfkrh=sns라고 snsfksms=sns라는 snsdlfkrh=눈이라고 sns=눈 snsdptj=눈에서 wutheringwavesgkwlak=wutheringwaves하지마 leagueoflegendsgkwk=leagueoflegends하자 decideddlfksms=decided이라는 altaltgoTwlaks=밋밋했지만 xl=티 \
         gog digi rndm SNS Sns Xl QHD VPS GOG EP SP Snsdptj=Sns에서 WKD=짱 THS=쏜 dO=얘 DP=예 Dkssud=안녕 ZZZZ=ㅋㅋㅋㅋ Qhddmf=뽕을 Qhddlfkd=뽕이랑 Tpsdms=쎈은", f(false, 0));
    for n in [-2, 0, 2] {   // 비타민 C 먹어: 한국어를 치던 중이면 한글 상태 유지
        let [c, oo] = ["C", "OO"].map(|w| d.in_flow(d.decide(&k(w), true, None), &k(w), true, n));
        assert!(c.converted == "C" && c.same_mode == (n < 0) && oo.converted == "OO" && oo.same_mode);
    }
}

#[test]
fn pieces() {
    let d = det(1);
    let f = |h| { let d = &d; move |s: &str| {
        let mut l: Vec<Piece> = Vec::new();
        for c in s.chars() {
            if c.is_ascii_alphabetic() {
                if l.last().is_none_or(|p| !p.tail.is_empty()) { l.push(Piece::default()); }
                l.last_mut().unwrap().keys.push(Stroke::from_char(c));
            } else { l.last_mut().unwrap().tail.push(c); }
        }
        show(d.decide_pieces(&l, h))
    } };
    all("tlwms2dml=시즌2의 quf5ro=별5개 wp1ghl=제1회 vudwja10wja1=평점10점 dydfid16gb=용량16gb win7fkrh tlwms2hello", f(false));
    all("a4dydwl=a4용지 ps4fh=ps4로 gta5rk=gta5가 s24=s anrp10kg=무게10kg KBS1dp=KBS1에 T1rk=T1가 d0d m3m t1qkf a1cls zz2wja tlwms2dml quf5roz q2 t8", f(true));
    all("fkrh=라고 dydwl=용지 sk ray cmd", |s| show(d.decide_after_code(&k(s))));
}
