//! Tidying recognised text (v1.25.0). Windows' recogniser returns half-width
//! punctuation even in the middle of Chinese text ("你好,世界(测试)."), which
//! then has to be corrected by hand. Marks that belong to Chinese text become
//! full-width; numbers, times, addresses and Latin text are left alone.

/// Characters written without spaces between them (for joining words).
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

/// Chinese characters proper (not punctuation, kana or Hangul).
fn is_han(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// A mark after which the text is still "Chinese": a Han character or a
/// full-width mark that closes something.
fn chinese_before(c: char) -> bool {
    is_han(c) || matches!(c, '）' | '》' | '」' | '』' | '】' | '”' | '’' | '％')
}

fn full(c: char) -> Option<char> {
    Some(match c {
        ',' => '，',
        ';' => '；',
        ':' => '：',
        '?' => '？',
        '!' => '！',
        '.' => '。',
        '(' => '（',
        ')' => '）',
        _ => return None,
    })
}

/// One line of recognised text.
pub fn punctuate(line: &str) -> String {
    let src: Vec<char> = line.chars().collect();
    let mut out = src.clone();
    let prev = |i: usize| src[..i].iter().rev().copied().find(|c| *c != ' ');
    let next = |i: usize| src[i + 1..].iter().copied().find(|c| *c != ' ');

    // Brackets go in pairs: both or neither.
    let mut open: Vec<usize> = Vec::new();
    for i in 0..src.len() {
        match src[i] {
            '(' => open.push(i),
            ')' => {
                if let Some(a) = open.pop() {
                    let near = prev(a).map_or(false, chinese_before) || next(i).map_or(false, is_han);
                    if near || src[a + 1..i].iter().any(|c| is_han(*c)) {
                        out[a] = '（';
                        out[i] = '）';
                    }
                } else if prev(i).map_or(false, is_han) {
                    // The other half is on the line above, or was misread.
                    out[i] = '）';
                }
            }
            _ => {}
        }
    }
    for a in open {
        if next(a).map_or(false, is_han) {
            out[a] = '（';
        }
    }

    for i in 0..src.len() {
        let c = src[i];
        if !matches!(c, ',' | ';' | ':' | '?' | '!' | '.') {
            continue;
        }
        // (A bracket turned full-width just now counts as Chinese.)
        let before = src[..i].iter().zip(&out[..i]).rev().find(|(s, _)| **s != ' ').map(|(_, o)| *o);
        let after = next(i);
        let b = before.map_or(false, chinese_before);
        let change = match c {
            // "报告.docx", "3.中文" and "..." stay.
            '.' => b && after.map_or(true, |n| is_han(n) || matches!(n, '”' | '’' | '」' | '）')) && src.get(i + 1) != Some(&'.'),
            // "9:30", "http://" stay; "Word,中文" and "Q:中文" change.
            _ => b || (after.map_or(false, is_han) && before.map_or(false, |p| p.is_ascii_alphanumeric() || p == '%')),
        };
        if change {
            out[i] = full(c).unwrap();
        }
    }

    // No space on either side of a mark that is full-width now.
    let mut text = String::with_capacity(line.len() + 8);
    for i in 0..src.len() {
        if src[i] == ' ' {
            let left = out[..i].iter().zip(&src[..i]).rev().find(|(_, s)| **s != ' ');
            let right = out[i + 1..].iter().zip(&src[i + 1..]).find(|(_, s)| **s != ' ');
            let turned = |p: Option<(&char, &char)>| p.map_or(false, |(o, s)| o != s);
            if turned(left) || turned(right) {
                continue;
            }
        }
        text.push(out[i]);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::punctuate as p;

    #[test]
    fn chinese_marks_become_full_width() {
        assert_eq!(p("你好,世界."), "你好，世界。");
        assert_eq!(p("请各单位于5月3日前上报;逾期不候!"), "请各单位于5月3日前上报；逾期不候！");
        assert_eq!(p("是否参加?"), "是否参加？");
        assert_eq!(p("时间:9:30-11:00"), "时间：9:30-11:00");
        assert_eq!(p("附件 : 报名表"), "附件：报名表");
        assert_eq!(p("使用Word,然后保存"), "使用Word，然后保存");
        assert_eq!(p("他说(大意):可以."), "他说（大意）：可以。");
    }

    #[test]
    fn brackets_in_pairs() {
        assert_eq!(p("沙特阿美(Aramco)项目"), "沙特阿美（Aramco）项目");
        assert_eq!(p("f(x) = 2"), "f(x) = 2");
        assert_eq!(p("Notes (见附件)"), "Notes（见附件）");
        assert_eq!(p("(一)总体要求"), "（一）总体要求");
        assert_eq!(p("续上行内容)"), "续上行内容）");
        assert_eq!(p(":) ok"), ":) ok");
    }

    #[test]
    fn numbers_addresses_and_latin_stay() {
        for s in [
            "Hello, world. (Really?)",
            "https://example.com/a?b=1",
            "报告.docx",
            "第1,234页",
            "3.14",
            "10:30",
            "1.总则",
            "等等...",
            "",
        ] {
            assert_eq!(p(s), s);
        }
    }
}
