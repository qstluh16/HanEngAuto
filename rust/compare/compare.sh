#!/bin/bash
# 원본 판정기와 러스트 판정기에 같은 입력을 넣고 결과를 비교: ./compare.sh [시드]   (Git Bash, 임시 파일은 target/compare)
cd "$(dirname "$0")"; seed=${1:-1}; t=../target/compare; mkdir -p $t
res=(); for f in words_en.txt words_en_more.txt words_ko.txt words_en_sure.txt words_community.tsv words_acronym.txt words_noun.txt; do res+=("/resource:..\\..\\src\\$f,$f"); done
MSYS_NO_PATHCONV=1 "$WINDIR/Microsoft.NET/Framework64/v4.0.30319/csc.exe" /nologo /optimize+ /target:exe /codepage:65001 "/out:..\\target\\compare\\dump_cs.exe" "${res[@]}" "..\\..\\src\\Core.cs" "..\\..\\src\\Words.cs" Dump.cs || exit 1
(cd .. && cargo build --release --example dump -q) || exit 1
py -3 inputs.py $t/in$seed.txt $seed || exit 1
for l in 0 1 2; do $t/dump_cs.exe $t/in$seed.txt $t/cs$seed-$l.txt $l & cargo run -q --release --example dump -- $t/in$seed.txt $t/rs$seed-$l.txt $l & done; wait
bad=0
for l in 0 1 2; do
  n=$(wc -l < $t/in$seed.txt); m=$(wc -l < $t/cs$seed-$l.txt); diffs=$(diff $t/cs$seed-$l.txt $t/rs$seed-$l.txt | grep -c "^<")
  echo "민감도 $l: 입력 $n 줄, 원본 결과 $m 줄, 다른 줄 $diffs"; [ "$n" = "$m" ] && [ "$diffs" = 0 ] || bad=1
done
exit $bad
