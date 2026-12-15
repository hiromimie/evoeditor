//! 利用者への文言。文言 ID と引数でコアから渡し、翻訳はフロントエンドが行う (ADR-0012)。

/// 文言 ID と引数。引数の文字列は、制御文字を除いた後のもの (05 §4.4)。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Message {
    /// 文言 ID (`領域-項目-詳細`。ADR-0046)
    pub id: String,
    /// 引数
    pub args: Vec<(String, MessageArg)>,
}

impl Message {
    /// 引数なし。
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            args: Vec::new(),
        }
    }

    /// 引数を足す。
    pub fn arg(mut self, name: impl Into<String>, value: impl Into<MessageArg>) -> Self {
        self.args.push((name.into(), value.into()));
        self
    }

    /// 引数を探す。
    pub fn get(&self, name: &str) -> Option<&MessageArg> {
        self.args.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }
}

/// 文言の引数。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MessageArg {
    /// 文字列
    Str(String),
    /// 数
    Num(i64),
    /// 別の文言 (理由などを翻訳して埋め込む)
    Message(Box<Message>),
}

impl From<&str> for MessageArg {
    fn from(s: &str) -> Self {
        MessageArg::Str(s.to_owned())
    }
}
impl From<String> for MessageArg {
    fn from(s: String) -> Self {
        MessageArg::Str(s)
    }
}
impl From<i64> for MessageArg {
    fn from(n: i64) -> Self {
        MessageArg::Num(n)
    }
}
impl From<usize> for MessageArg {
    fn from(n: usize) -> Self {
        MessageArg::Num(i64::try_from(n).unwrap_or(i64::MAX))
    }
}
impl From<u64> for MessageArg {
    fn from(n: u64) -> Self {
        MessageArg::Num(i64::try_from(n).unwrap_or(i64::MAX))
    }
}
impl From<Message> for MessageArg {
    fn from(m: Message) -> Self {
        MessageArg::Message(Box::new(m))
    }
}

/// 利用者への表示 (05 §6.1)。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Notice {
    /// 文言
    pub message: Message,
    /// 重要度
    pub severity: Severity,
}

impl Notice {
    /// 知らせ。
    pub fn info(message: Message) -> Self {
        Self {
            message,
            severity: Severity::Info,
        }
    }
    /// 警告。
    pub fn warning(message: Message) -> Self {
        Self {
            message,
            severity: Severity::Warning,
        }
    }
    /// 誤り。
    pub fn error(message: Message) -> Self {
        Self {
            message,
            severity: Severity::Error,
        }
    }
}

/// 重要度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Severity {
    /// 知らせ
    Info,
    /// 警告
    Warning,
    /// 誤り
    Error,
}
