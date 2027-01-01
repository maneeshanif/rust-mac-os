//! Design tokens. Contrast of text on surface is at least 4.5:1 in both modes.
pub struct Theme { pub surface: u32, pub side: u32, pub raised: u32, pub text: u32, pub muted: u32, pub accent: u32, pub on_accent: u32, pub line: u32, pub danger: u32 }

pub const LIGHT: Theme = Theme { surface: 0xfbfaf7, side: 0xf0eee9, raised: 0xffffff, text: 0x1d1f1e, muted: 0x5c605d, accent: 0x0b6e62, on_accent: 0xffffff, line: 0xdedcd6, danger: 0xb3382c };
pub const DARK: Theme = Theme { surface: 0x1c1e1d, side: 0x252827, raised: 0x2c302f, text: 0xecebe6, muted: 0xa3a7a2, accent: 0x5cc7b6, on_accent: 0x10201d, line: 0x3a3f3d, danger: 0xf08a7c };

/// High contrast: black surfaces, white text, yellow accent.
pub const CONTRAST: Theme = Theme { surface: 0x000000, side: 0x000000, raised: 0x101010, text: 0xffffff, muted: 0xffffff, accent: 0xffe600, on_accent: 0x000000, line: 0xffffff, danger: 0xff6b5e };

/// Wallpapers: sky top, sky bottom, near hill.
pub const WALLS: [(&str, [u32; 3]); 4] = [
    ("Lagoon", [0x123a44, 0x6fa89c, 0x0f3136]), ("Dusk", [0x22304f, 0xb58c86, 0x1d2238]),
    ("Moss", [0x1f3328, 0x9db08a, 0x16261c]), ("Slate", [0x262b33, 0x8b95a1, 0x1c2027]),
];
