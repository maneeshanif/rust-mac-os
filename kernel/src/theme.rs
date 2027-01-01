//! Design tokens. Contrast of text on surface is at least 4.5:1 in both modes.
pub struct Theme { pub surface: u32, pub side: u32, pub raised: u32, pub text: u32, pub muted: u32, pub accent: u32, pub on_accent: u32, pub line: u32, pub danger: u32 }

pub const LIGHT: Theme = Theme { surface: 0xffffff, side: 0xeeeff2, raised: 0xffffff, text: 0x1d1d1f, muted: 0x5e5e63, accent: 0x0a64d8, on_accent: 0xffffff, line: 0xdcdce0, danger: 0xb3382c };
pub const DARK: Theme = Theme { surface: 0x1e1e20, side: 0x28282b, raised: 0x323236, text: 0xf2f2f4, muted: 0xa8a8ae, accent: 0x4c9dff, on_accent: 0x08182e, line: 0x404045, danger: 0xf08a7c };

/// High contrast: black surfaces, white text, yellow accent.
pub const CONTRAST: Theme = Theme { surface: 0x000000, side: 0x000000, raised: 0x101010, text: 0xffffff, muted: 0xffffff, accent: 0xffe600, on_accent: 0x000000, line: 0xffffff, danger: 0xff6b5e };

/// Wallpapers: background top, background bottom, then four ribbons of colour.
pub const WALLS: [(&str, [u32; 6]); 4] = [
    ("Aurora", [0x1b1464, 0x3a2a9c, 0x6d3fd1, 0xd9509f, 0xff8a5c, 0xffc46b]),
    ("Ocean", [0x04204a, 0x0a4a86, 0x0f74b8, 0x18a0c9, 0x4fd0c4, 0xb8efd8]),
    ("Dune", [0x3b1d4e, 0x8a3b63, 0xc75a55, 0xe9854a, 0xf5ad55, 0xfbd38a]),
    ("Graphite", [0x15181d, 0x262b33, 0x353c47, 0x4a5361, 0x687384, 0x93a0b2]),
];
