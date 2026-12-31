//! 改行の種類と規則 (04 §8.5、ADR-0022、ADR-0036)。

/// 改行の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Eol {
    /// `\r\n`
    CrLf,
    /// `\n`
    Lf,
    /// `\r`
    Cr,
}

impl Eol {
    /// 改行の文字列。
    pub fn as_str(self) -> &'static str {
        match self {
            Eol::CrLf => "\r\n",
            Eol::Lf => "\n",
            Eol::Cr => "\r",
        }
    }

    /// 設定と引数での名前 (`crlf`、`lf`、`cr`)。
    pub fn name(self) -> &'static str {
        match self {
            Eol::CrLf => "crlf",
            Eol::Lf => "lf",
            Eol::Cr => "cr",
        }
    }

    /// 名前から。
    pub fn from_name(name: &str) -> Option<Eol> {
        match name.to_ascii_lowercase().as_str() {
            "crlf" => Some(Eol::CrLf),
            "lf" => Some(Eol::Lf),
            "cr" => Some(Eol::Cr),
            _ => None,
        }
    }

    /// 文字列の中の改行 (CR、LF、CRLF) をこの改行にそろえる。
    pub fn normalize(self, s: &str) -> String {
        if self.is_unified(s) {
            return s.to_owned();
        }
        let mut out = String::with_capacity(s.len());
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    out.push_str(self.as_str());
                }
                '\n' => out.push_str(self.as_str()),
                c => out.push(c),
            }
        }
        out
    }

    /// [`normalize`](Self::normalize) と同じ。もうそろっていれば、写しを作らずに返す。
    pub fn normalize_owned(self, s: String) -> String {
        if self.is_unified(&s) {
            s
        } else {
            self.normalize(&s)
        }
    }

    /// 改行がすべてこの種類か。
    fn is_unified(self, s: &str) -> bool {
        let b = s.as_bytes();
        match self {
            Self::Lf => !b.contains(&b'\r'),
            Self::Cr => !b.contains(&b'\n'),
            Self::CrLf => b.iter().enumerate().all(|(i, c)| match c {
                b'\r' => b.get(i + 1) == Some(&b'\n'),
                b'\n' => i > 0 && b[i - 1] == b'\r',
                _ => true,
            }),
        }
    }
}

/// 改行の種類ごとの数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EolCounts {
    /// CRLF の数
    pub crlf: usize,
    /// LF の数
    pub lf: usize,
    /// CR の数
    pub cr: usize,
}

impl EolCounts {
    /// バイト列を数える。塊をまたぐ CR は `pending_cr` で持ち越す。
    pub fn scan(&mut self, bytes: &[u8], pending_cr: &mut bool) {
        for &b in bytes {
            if *pending_cr {
                *pending_cr = false;
                if b == b'\n' {
                    self.crlf += 1;
                    continue;
                }
                self.cr += 1;
            }
            match b {
                b'\r' => *pending_cr = true,
                b'\n' => self.lf += 1,
                _ => {}
            }
        }
    }

    /// 合計。
    pub fn total(&self) -> usize {
        self.crlf + self.lf + self.cr
    }

    /// 2種類以上の改行が混ざっているか。
    pub fn is_mixed(&self) -> bool {
        [self.crlf, self.lf, self.cr]
            .iter()
            .filter(|&&n| n > 0)
            .count()
            > 1
    }

    /// 新しく入力する改行を決める (04 §8.5)。改行がなければ `default`。
    /// 数が同じときは CRLF、LF、CR の順に選ぶ。
    pub fn dominant(&self, default: Eol) -> Eol {
        if self.total() == 0 {
            return default;
        }
        let mut best = (Eol::CrLf, self.crlf);
        for (eol, n) in [(Eol::Lf, self.lf), (Eol::Cr, self.cr)] {
            if n > best.1 {
                best = (eol, n);
            }
        }
        best.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dominant_rules() {
        let c = EolCounts {
            crlf: 1,
            lf: 1,
            cr: 1,
        };
        assert_eq!(c.dominant(Eol::Lf), Eol::CrLf);
        let c = EolCounts {
            crlf: 0,
            lf: 2,
            cr: 2,
        };
        assert_eq!(c.dominant(Eol::CrLf), Eol::Lf);
        assert_eq!(EolCounts::default().dominant(Eol::Lf), Eol::Lf);
    }

    #[test]
    fn normalize() {
        assert_eq!(Eol::CrLf.normalize("a\nb\r\nc\rd"), "a\r\nb\r\nc\r\nd");
        assert_eq!(Eol::Lf.normalize("a\r\n\r\n"), "a\n\n");
        for s in [
            "",
            "a\nb",
            "a\r\nb\r\n",
            "\n",
            "\r",
            "\r\r\n",
            "\n\r",
            "a\r\nb\n",
            "a\rb",
        ] {
            for eol in [Eol::Lf, Eol::CrLf, Eol::Cr] {
                let want = s
                    .replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .replace('\n', eol.as_str());
                assert_eq!(eol.normalize(s), want, "{s:?}");
                assert_eq!(eol.normalize_owned(s.to_owned()), want, "{s:?}");
            }
        }
    }

    #[test]
    fn scan_across_chunks() {
        let mut c = EolCounts::default();
        let mut p = false;
        c.scan(b"a\r", &mut p);
        c.scan(b"\nb\r", &mut p);
        c.scan(b"c", &mut p);
        assert_eq!((c.crlf, c.lf, c.cr), (1, 0, 1));
    }
}
