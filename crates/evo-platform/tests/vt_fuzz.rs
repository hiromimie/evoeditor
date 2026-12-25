//! VT の入力の解釈器の乱数の試験 (09 §2)。どんな入力でも落ちず、溜め続けない。

use evo_platform::vt::VtParser;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// 落ちたか、遅かった入力を出す。
struct Guard(String, std::time::Instant);
impl Drop for Guard {
    fn drop(&mut self) {
        if std::thread::panicking() || self.1.elapsed().as_millis() > 500 {
            eprintln!("INPUT {:?} took {:?}", self.0, self.1.elapsed());
        }
    }
}

const ATOMS: &[&str] = &[
    "\u{1b}",
    "[",
    "]",
    "O",
    "<",
    ";",
    ":",
    "~",
    "_",
    "M",
    "m",
    "R",
    "u",
    "I",
    "?",
    "0",
    "1",
    "9",
    "200",
    "201",
    "65535",
    "4294967296",
    "99999999999999999999",
    "55357",
    "56832",
    "56320",
    "-",
    "\u{1b}[200~",
    "\u{1b}[201~",
    "\u{1b}[<0;",
    "\u{1b}[<35;1;1M",
    "\u{1b}[13;28;13;1;0;1_",
    "\u{1b}[0;0;55357;1;0;1_",
    "\u{1b}[0;0;56832;1;0;65535_",
    "\u{1b}[M",
    "a",
    "あ",
    "😀",
    "\r",
    "\n",
    "\0",
    "\u{7f}",
    "\u{9b}",
    "\u{1b}P",
    "\u{1b}\\",
    "\u{7}",
    " ",
    "A",
    "Z",
    "$",
    "^",
    "@",
];

#[test]
fn any_input_is_parsed_without_panic() {
    for seed in 1..=1_500u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut p = VtParser::new();
        let mut out = Vec::new();
        let n = r.below(30);
        let all: String = (0..n).map(|_| ATOMS[r.below(ATOMS.len())]).collect();
        let began = std::time::Instant::now();
        let _guard = Guard(all.clone(), began);
        // 文字の境目で、ばらばらに分けて渡す
        let chars: Vec<char> = all.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let k = 1 + r.below(6);
            let piece: String = chars[i..(i + k).min(chars.len())].iter().collect();
            p.feed(&piece, &mut out);
            if r.below(5) == 0 {
                p.flush(&mut out);
            }
            i += k;
        }
        p.flush(&mut out);
        let _ = p.pending();
        let _ = out.len();
    }
}

/// 終わりのない列を送り続けても、いつまでも溜めない。
#[test]
fn an_unfinished_sequence_is_not_kept_forever() {
    for head in [
        "\u{1b}[",
        "\u{1b}[<",
        "\u{1b}]",
        "\u{1b}P",
        "\u{1b}O",
        "\u{1b}[1;",
    ] {
        let mut p = VtParser::new();
        let mut out = Vec::new();
        p.feed(head, &mut out);
        let t = std::time::Instant::now();
        for _ in 0..20_000 {
            p.feed("1;1;1;1;1;1;1;1;", &mut out);
        }
        let dbg = format!("{p:?}");
        assert!(
            dbg.len() < 64 << 10 && t.elapsed().as_secs() < 5,
            "{head:?}: kept {} bytes, took {:?}",
            dbg.len(),
            t.elapsed()
        );
    }
}

/// ESC O の後ろが ASCII でなくても落ちない。
#[test]
fn ss3_followed_by_a_wide_character() {
    for s in [
        "\u{1b}Oあ",
        "\u{1b}O😀x",
        "\u{1b}[0;0;27;1;0;1_\u{1b}[0;0;79;1;0;1_\u{1b}[0;0;12354;1;0;1_",
    ] {
        let mut p = VtParser::new();
        let mut out = Vec::new();
        p.feed(s, &mut out);
        p.flush(&mut out);
    }
}
