//! 色の型と、色の少ない画面で使う近い色への置き換え。

/// 色。既定の見た目は端末の16色だけで作る (05 §5.1)。テーマ (05 §5.3) は 16色の残りと
/// 24ビット色も使える。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// 端末の既定
    Default,
    /// 赤
    Red,
    /// 緑
    Green,
    /// 黄
    Yellow,
    /// 青
    Blue,
    /// 紫
    Magenta,
    /// 水色
    Cyan,
    /// 灰 (明るい黒)
    Gray,
    /// 白 (明るい白)
    White,
    /// 黒
    Black,
    /// 16色の番号 (0〜15)
    Ansi(u8),
    /// 24ビット色。使えない端末では近い色に置き換える
    Rgb(u8, u8, u8),
}

impl Color {
    /// 16色の番号 (24ビット色は `None`)。
    pub fn index(self) -> Option<u8> {
        Some(match self {
            Color::Default | Color::Rgb(..) => return None,
            Color::Black => 0,
            Color::Red => 1,
            Color::Green => 2,
            Color::Yellow => 3,
            Color::Blue => 4,
            Color::Magenta => 5,
            Color::Cyan => 6,
            Color::Gray => 8,
            Color::White => 15,
            Color::Ansi(n) => n & 15,
        })
    }
}

/// 16色の代表の値 (xterm の既定)。
const ANSI16: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (205, 0, 0),
    (0, 205, 0),
    (205, 205, 0),
    (0, 0, 238),
    (205, 0, 205),
    (0, 205, 205),
    (229, 229, 229),
    (127, 127, 127),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (92, 92, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

fn dist(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let d = |x: u8, y: u8| (x as i32 - y as i32).unsigned_abs();
    d(a.0, b.0).pow(2) + d(a.1, b.1).pow(2) + d(a.2, b.2).pow(2)
}

/// 16色のうち、一番近いものの番号。
pub fn nearest16(r: u8, g: u8, b: u8) -> u8 {
    (0..16u8)
        .min_by_key(|&i| dist(ANSI16[i as usize], (r, g, b)))
        .unwrap_or(7)
}

/// 256色の番号 (16 から) の色。6x6x6 の立方体と、灰色の帯。
pub fn ansi256(i: u8) -> (u8, u8, u8) {
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    if i >= 232 {
        let v = 8 + (i - 232) * 10;
        return (v, v, v);
    }
    let n = usize::from(i - 16);
    (STEPS[n / 36], STEPS[n / 6 % 6], STEPS[n % 6])
}

/// 見た目の近さで比べるための色 (OKLab)。RGB の近さでは、淡い地の色が別の色みに化ける。
fn oklab((r, g, b): (u8, u8, u8)) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_5 * r + 0.536_332_5 * g + 0.051_446 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_397 * b).cbrt();
    let s = (0.088_302_5 * r + 0.281_718_8 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_3 * l + 0.793_617_8 * m - 0.004_072 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904 * l + 0.782_771_8 * m - 0.808_675_8 * s,
    ]
}

/// 256色のうち、見た目が一番近いもの (最初の16色は端末ごとに違うので使わない)。
pub fn nearest256(r: u8, g: u8, b: u8) -> u8 {
    static LAB: std::sync::LazyLock<Vec<[f32; 3]>> =
        std::sync::LazyLock::new(|| (16..=255).map(|i| oklab(ansi256(i))).collect());
    let c = oklab((r, g, b));
    let far = |x: &[f32; 3]| (0..3).map(|k| (x[k] - c[k]).powi(2)).sum::<f32>();
    (16..=255u8)
        .zip(LAB.iter())
        .min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
        .map_or(255, |(i, _)| i)
}
