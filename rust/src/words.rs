//! 단어 목록은 exe 안에 들어 있음 (원본과 같은 ../src/words_*.txt 를 그대로 씀)
use crate::core::Detector;

const EN: &str = include_str!("../../src/words_en.txt");
const EN_MORE: &str = include_str!("../../src/words_en_more.txt");
const EN_SURE: &str = include_str!("../../src/words_en_sure.txt");
const KO: &str = include_str!("../../src/words_ko.txt");
const COMMUNITY: &str = include_str!("../../src/words_community.tsv");
const ACRONYM: &str = include_str!("../../src/words_acronym.txt");
const NOUN: &str = include_str!("../../src/words_noun.txt");

fn lines(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.trim_start_matches('\u{feff}').lines().filter(|l| !l.starts_with('#'))
}

fn load(text: &'static str) -> Vec<&'static str> {
    lines(text).flat_map(|l| l.split([' ', '\t'])).filter(|w| !w.is_empty()).collect()
}

pub fn english() -> Vec<String> {
    let mut l: Vec<String> = load(EN).into_iter().chain(load(EN_MORE)).map(String::from).collect();
    l.extend(community(false));
    l
}

pub fn korean() -> Vec<String> {
    let mut l: Vec<String> = load(KO).into_iter().map(String::from).collect();
    l.extend(community(true));
    l
}

pub fn more_english() -> Vec<&'static str> { load(EN_MORE) }
pub fn sure_english() -> Vec<&'static str> { load(EN_SURE) }
pub fn acronyms() -> Vec<&'static str> { load(ACRONYM) }

/// exe 안의 단어 목록을 모두 넣은 판정기
pub fn new_detector() -> Detector {
    Detector::new(&english(), &korean(), &sure_english(), &more_english(), &acronyms(), &load(NOUN))
}

/// 커뮤니티 단어장(탭 구분): korean 이면 표기·별칭(한글), 아니면 영문 표기(알파벳 3글자 이상)
pub fn community(korean: bool) -> Vec<String> {
    let mut list = Vec::new();
    for line in lines(COMMUNITY) {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 4 { continue; }
        let cols: &[&str] = if korean { &[f[0], f[2]] } else { &[f[3]] };
        for t in cols.iter().flat_map(|c| c.split(',')).map(str::trim) {
            if korean && t.chars().count() >= 2 && t.chars().all(|c| ('가'..='힣').contains(&c)) {
                list.push(t.to_string());
            } else if !korean && t.len() >= 3 && t.bytes().all(|c| c.is_ascii_alphabetic()) {
                list.push(t.to_ascii_lowercase());
            }
        }
    }
    list
}
