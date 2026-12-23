//! JSON-RPC の枠 (`Content-Length` の見出しと本文。04 §11.2)。

use std::io::{self, BufRead, Write};

/// 1つの通知の大きさの上限 (これを超える見出しは壊れたものとして断る)。
pub const MAX_MESSAGE: usize = 64 * 1024 * 1024;

/// 見出しの1行の長さの上限。
const MAX_HEADER_LINE: u64 = 8 * 1024;

/// 1つ書く。
pub fn write_message(w: &mut dyn Write, body: &[u8]) -> io::Result<()> {
    // 見出しと本文を1回で書く (管への細かな書き込みを増やさない)
    let mut buf = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    buf.extend_from_slice(body);
    w.write_all(&buf)?;
    w.flush()
}

/// 1つ読む。入力が終わっていれば `None`。
pub fn read_message(r: &mut dyn BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut len: Option<usize> = None;
    let mut line = String::new();
    let mut first = true;
    loop {
        line.clear();
        let n = io::Read::take(&mut *r, MAX_HEADER_LINE).read_line(&mut line)?;
        if n as u64 == MAX_HEADER_LINE && !line.ends_with('\n') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "header too long",
            ));
        }
        if n == 0 {
            if first {
                return Ok(None);
            }
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "header cut"));
        }
        first = false;
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            if len.is_some() {
                break;
            }
            continue; // 見出しの前の空の行は読み飛ばす
        }
        if let Some((k, v)) = l.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            let n: usize = v
                .trim()
                .parse()
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad Content-Length"))?;
            if n > MAX_MESSAGE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "message too large",
                ));
            }
            len = Some(n);
        }
    }
    let n = len.unwrap_or(0);
    let mut body = vec![0; n];
    r.read_exact(&mut body)?;
    Ok(Some(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut buf = Vec::new();
        write_message(&mut buf, b"{\"a\":1}").unwrap();
        write_message(&mut buf, "{\"b\":\"あ\"}".as_bytes()).unwrap();
        let mut r = std::io::Cursor::new(buf);
        assert_eq!(read_message(&mut r).unwrap().unwrap(), b"{\"a\":1}");
        assert_eq!(
            read_message(&mut r).unwrap().unwrap(),
            "{\"b\":\"あ\"}".as_bytes()
        );
        assert_eq!(read_message(&mut r).unwrap(), None);
    }

    #[test]
    fn other_headers_and_bad_length() {
        let mut r =
            std::io::Cursor::new(b"Content-Type: x\r\ncontent-length: 2\r\n\r\n{}".to_vec());
        assert_eq!(read_message(&mut r).unwrap().unwrap(), b"{}");
        let mut r = std::io::Cursor::new(b"Content-Length: zz\r\n\r\n".to_vec());
        assert!(read_message(&mut r).is_err());
        let mut r = std::io::Cursor::new(b"Content-Length: 5\r\n\r\n{}".to_vec());
        assert!(read_message(&mut r).is_err());
        // 改行のない出力を、いつまでも溜めない
        let mut r = std::io::Cursor::new(vec![b'x'; 1 << 20]);
        assert!(read_message(&mut r).is_err());
        assert!(r.position() < 64 * 1024);
    }
}
