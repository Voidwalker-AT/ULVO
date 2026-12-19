use std::io::IsTerminal;

pub const VALID_TIERS: [&str; 5] = ["truecolor", "ansi256", "ansi16", "unicode_mono", "ascii"];

// 16x16 ULVO hexagonal vault emblem:
// '.' = transparent, 'B' = deep obsidian-navy body, 'E' = emerald-teal border, 'C' = bright cyan vault core
const ULVO_GRID_16X16: [&str; 16] = [
    ".....EEEEEE.....",
    "...EEBBBBBBEE...",
    "..EBBBBBBBBBBEE.",
    ".EBBCCCCCCCCBBE.",
    ".EBCCBBBBBBCCBE.",
    ".EBCBBBBBBBBBCBE",
    ".EBCBBCCCCBBCBE.",
    ".EBCBBCBBBCBCBE.",
    ".EBCBBCBBBCBCBE.",
    ".EBCBBCCCCBBCBE.",
    ".EBCBBBBBBBBBCBE",
    ".EBCCBBBBBBCCBE.",
    ".EBBCCCCCCCCBBE.",
    "..EBBBBBBBBBBEE.",
    "...EEBBBBBBEE...",
    ".....EEEEEE.....",
];

fn cell_rgb(ch: u8) -> Option<(u8, u8, u8)> {
    match ch {
        b'B' => Some((18, 28, 48)),
        b'E' => Some((16, 185, 129)),
        b'C' => Some((56, 224, 248)),
        _ => None,
    }
}

fn rgb_to_ansi256(rgb: (u8, u8, u8)) -> u8 {
    let r = (rgb.0 as u16 * 5 / 255) as u8;
    let g = (rgb.1 as u16 * 5 / 255) as u8;
    let b = (rgb.2 as u16 * 5 / 255) as u8;
    16 + 36 * r + 6 * g + b
}

fn rgb_to_ansi16(rgb: (u8, u8, u8)) -> (u8, u8) {
    match rgb {
        (_, g, b) if g >= 180 && b >= 200 => (96, 106), // bright cyan
        (_, g, _) if g >= 150 => (92, 102),             // bright green/teal
        _ => (34, 44),                                  // deep blue/navy
    }
}

pub fn detect_terminal_tier(force_tier: Option<&str>, plain: bool) -> &'static str {
    if plain {
        return "ascii";
    }
    if let Some(ft) = force_tier {
        for valid in VALID_TIERS {
            if ft.eq_ignore_ascii_case(valid) {
                return valid;
            }
        }
    }
    if std::env::var_os("NO_COLOR").is_some() {
        return "unicode_mono";
    }
    if !std::io::stdout().is_terminal() {
        return "ascii";
    }
    let colorterm = std::env::var("COLORTERM").unwrap_or_default().to_ascii_lowercase();
    if colorterm.contains("truecolor") || colorterm.contains("24bit") || std::env::var_os("WT_SESSION").is_some() {
        return "truecolor";
    }
    let term = std::env::var("TERM").unwrap_or_default().to_ascii_lowercase();
    if term.contains("256color") {
        return "ansi256";
    }
    if !term.is_empty() && term != "dumb" {
        return "ansi16";
    }
    "ascii"
}

pub fn render_ulvo_icon_lines(tier: &str) -> Vec<String> {
    let mut lines = Vec::with_capacity(8);
    for pair in 0..8 {
        let top_row = ULVO_GRID_16X16[pair * 2].as_bytes();
        let bot_row = ULVO_GRID_16X16[pair * 2 + 1].as_bytes();
        let mut buf = String::new();
        for x in 0..16 {
            let t = cell_rgb(top_row[x]);
            let b = cell_rgb(bot_row[x]);
            match tier {
                "truecolor" | "ansi256" | "ansi16" => match (t, b) {
                    (None, None) => buf.push(' '),
                    (Some(tc), None) => match tier {
                        "truecolor" => buf.push_str(&format!("\x1b[38;2;{};{};{}m\u{2580}\x1b[0m", tc.0, tc.1, tc.2)),
                        "ansi256" => buf.push_str(&format!("\x1b[38;5;{}m\u{2580}\x1b[0m", rgb_to_ansi256(tc))),
                        _ => buf.push_str(&format!("\x1b[{}m\u{2580}\x1b[0m", rgb_to_ansi16(tc).0)),
                    },
                    (None, Some(bc)) => match tier {
                        "truecolor" => buf.push_str(&format!("\x1b[38;2;{};{};{}m\u{2584}\x1b[0m", bc.0, bc.1, bc.2)),
                        "ansi256" => buf.push_str(&format!("\x1b[38;5;{}m\u{2584}\x1b[0m", rgb_to_ansi256(bc))),
                        _ => buf.push_str(&format!("\x1b[{}m\u{2584}\x1b[0m", rgb_to_ansi16(bc).0)),
                    },
                    (Some(tc), Some(bc)) => match tier {
                        "truecolor" => buf.push_str(&format!("\x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m\u{2580}\x1b[0m", tc.0, tc.1, tc.2, bc.0, bc.1, bc.2)),
                        "ansi256" => buf.push_str(&format!("\x1b[38;5;{}m\x1b[48;5;{}m\u{2580}\x1b[0m", rgb_to_ansi256(tc), rgb_to_ansi256(bc))),
                        _ => buf.push_str(&format!("\x1b[{};{}m\u{2580}\x1b[0m", rgb_to_ansi16(tc).0, rgb_to_ansi16(bc).1)),
                    },
                },
                "unicode_mono" => {
                    let tc = top_row[x];
                    let bc = bot_row[x];
                    if tc == b'.' && bc == b'.' {
                        buf.push(' ');
                    } else if tc == b'C' && bc == b'C' {
                        buf.push('\u{2588}');
                    } else if tc == b'C' {
                        buf.push('\u{2580}');
                    } else if bc == b'C' {
                        buf.push('\u{2584}');
                    } else if tc == b'E' || bc == b'E' {
                        buf.push('\u{2592}');
                    } else {
                        buf.push('\u{2591}');
                    }
                }
                _ => {
                    let tc = top_row[x];
                    let bc = bot_row[x];
                    if tc == b'.' && bc == b'.' {
                        buf.push(' ');
                    } else if tc == b'C' || bc == b'C' {
                        buf.push('#');
                    } else if tc == b'E' || bc == b'E' {
                        buf.push('+');
                    } else {
                        buf.push('.');
                    }
                }
            }
        }
        lines.push(buf);
    }
    lines
}


pub fn render_ulvo_logo_banner(tier: &str, version: &'static str) -> String {
    let icon = render_ulvo_icon_lines(tier);
    let meta = [
        "".to_string(),
        format!("ULVO v{version}"),
        "Unified Local Vault Orchestrator".to_string(),
        format!("Tier: {tier}"),
        "Resource Lifecycle & Storage Governance".to_string(),
        "".to_string(),
        "".to_string(),
        "".to_string(),
    ];
    let mut out = Vec::with_capacity(8);
    for i in 0..8 {
        if meta[i].is_empty() {
            out.push(icon[i].clone());
        } else {
            out.push(format!("{}   {}", icon[i], meta[i]));
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ux02_ulvo_all_five_tiers_render_8_lines() {
        for tier in VALID_TIERS {
            let lines = render_ulvo_icon_lines(tier);
            assert_eq!(lines.len(), 8, "tier {tier} must render 8 lines");
            let joined = lines.join("\n");
            if tier == "unicode_mono" || tier == "ascii" {
                assert!(!joined.contains("\x1b["), "tier {tier} must not emit ANSI escapes");
            }
            if tier == "ascii" {
                assert!(joined.is_ascii(), "ascii tier must be pure ASCII");
                assert!(joined.contains('#') && joined.contains('+'));
            }
        }
    }

    #[test]
    fn test_ux02_plain_forces_ascii() {
        assert_eq!(detect_terminal_tier(Some("truecolor"), true), "ascii");
        assert_eq!(detect_terminal_tier(Some("ansi256"), false), "ansi256");
    }
}
