//! Human presentation only. JSON serializers and child streams bypass this module.
use std::{fmt::Display, io::{self, IsTerminal}, sync::OnceLock};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Default, clap::ValueEnum, PartialEq, Eq)]
pub enum Color { #[default] Auto, Always, Never }
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum Tone { Heading, Success, Warning, Error, Info, Muted }
#[derive(Clone, Copy)]
pub struct Theme {
    pub stdout_color: bool,
    pub stderr_color: bool,
    pub unicode: bool,
    pub width: usize,
}
static THEME: OnceLock<Theme> = OnceLock::new();

// Native PowerShell pipelines may decode UTF-8 using an inherited OEM code
// page. JSON escapes preserve every value without changing console settings.
fn ascii_json(text: &str) -> std::borrow::Cow<'_,str> {
    if text.is_ascii() { return text.into(); }
    use std::fmt::Write;
    let mut out=String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() { out.push(c); }
        else { for unit in c.encode_utf16(&mut [0;2]) { let _=write!(out,"\\u{unit:04x}"); } }
    }
    out.into()
}
pub fn json(text: impl Display) { println!("{}",ascii_json(&text.to_string())); }

impl Theme {
    fn policy(color: Color, disabled: bool, terminal: bool, ansi: bool) -> bool {
        !disabled && match color { Color::Always => true, Color::Never => false, Color::Auto => terminal && ansi }
    }
    pub fn detect(color: Color, no_color: bool, ascii: bool, json: bool) -> Self {
        let out = io::stdout().is_terminal();
        let err = io::stderr().is_terminal();
        let disabled = json || no_color || std::env::var_os("NO_COLOR").is_some_and(|s| !s.is_empty());
        #[cfg(windows)]
        if !disabled && color != Color::Never {
            terminal::enable_vt();
        }
        Self {
            stdout_color: Self::policy(color, disabled, out, terminal::ansi(false)),
            stderr_color: Self::policy(color, disabled, err, terminal::ansi(true)),
            unicode: !ascii && terminal::utf8(),
            width: terminal::width().clamp(12, 240),
        }
    }
    pub fn paint(&self, text: &str, tone: Tone, stderr: bool) -> String {
        if !(if stderr { self.stderr_color } else { self.stdout_color }) { return text.into(); }
        let code = match tone { Tone::Heading => "36", Tone::Success => "32", Tone::Warning => "33", Tone::Error => "31", Tone::Info => "34", Tone::Muted => "90" };
        format!("\x1b[{code}m{text}\x1b[0m")
    }
    pub fn symbol(&self, tone: Tone) -> &'static str {
        match (self.unicode, tone) {
            (true, Tone::Success) => "✓", (false, Tone::Success) => "OK",
            (true, Tone::Error) => "✗", (false, Tone::Error) => "X",
            (_, Tone::Warning) => "!", _ => "",
        }
    }
    pub fn heading(&self, text: &str) -> String {
        wrap(&clean(text), self.width.saturating_sub(2).max(1)).into_iter()
            .map(|s| self.paint(&s, Tone::Heading, false)).collect::<Vec<_>>().join("\n")
    }
    #[allow(dead_code)]
    pub fn divider(&self, len: usize) -> String {
        let sym = if self.unicode { "─" } else { "-" };
        let n = len.min(self.width);
        sym.repeat(n)
    }
    pub fn field(&self, label: &str, value: &str) -> String {
        let label = clean(label); let value = clean(value);
        let column = 22.min(self.width / 3);
        let inline = label.len() <= column && self.width >= 40;
        let indent = if inline { column + 4 } else { 4 };
        let lines = wrap(&value, self.width.saturating_sub(indent).max(1));
        let mut out = if inline {
            format!("  {}{}  {}", self.paint(&label, Tone::Heading, false), " ".repeat(column-label.len()), lines[0])
        } else {
            let labels=wrap(&label,self.width.saturating_sub(2).max(1)).iter().map(|s|format!("  {}",self.paint(s,Tone::Heading,false))).collect::<Vec<_>>().join("\n");
            format!("{labels}\n    {}", lines[0])
        };
        for line in lines.iter().skip(1) { out.push_str(&format!("\n{}{line}", " ".repeat(indent))); }
        out
    }
    pub fn error(&self, message: &str) -> String {
        let mark = self.symbol(Tone::Error);
        let mut lines = wrap(&clean(message), self.width.saturating_sub(4).max(1));
        let first = lines.remove(0);
        let mut out = self.paint(&format!("{mark} {first}"), Tone::Error, true);
        for line in lines { out.push_str(&format!("\n  {line}")); }
        out.push_str("\n\n");
        let next = format!("{} Run 'ulvo --help' for command help.", if self.unicode { "→" } else { "->" });
        out.push_str(&wrap(&next, self.width).join("\n")); out
    }
    pub fn table(&self, headers: &[&str], rows: &[Vec<String>]) -> String {
        let mut widths: Vec<_> = headers.iter().map(|s| s.len()).collect();
        for row in rows { for (i, cell) in row.iter().enumerate() { widths[i] = widths[i].max(cell.len()); } }
        // Unicode/path values use labelled records rather than guessing terminal
        // cell widths. Values are never truncated or padded by UTF-8 byte length.
        let stacked = widths.iter().sum::<usize>() + headers.len()*2 > self.width
            || rows.iter().flatten().any(|s| !s.is_ascii() || s.chars().any(char::is_control));
        if stacked {
            return rows.iter().map(|row| headers.iter().zip(row).map(|(h,c)| self.field(h,c)).collect::<Vec<_>>().join("\n")).collect::<Vec<_>>().join("\n\n");
        }
        let line = |cells: &[String]| cells.iter().enumerate().map(|(i,c)| format!("{c:width$}",width=widths[i])).collect::<Vec<_>>().join("  ").trim_end().to_string();
        let mut out = self.paint(&line(&headers.iter().map(|s| s.to_string()).collect::<Vec<_>>()),Tone::Heading,false);
        for row in rows { out.push('\n'); out.push_str(&line(row)); }
        out
    }
}

// Conservative UTF-8 budgets avoid dependence on font-specific cell widths.
// Extended graphemes stay intact, including combining marks and emoji sequences.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for input in text.split('\n') {
        let mut row = String::new();
        for word in input.split_inclusive(char::is_whitespace) {
            if !row.is_empty() && row.len()+word.len()>width { rows.push(row);row=String::new(); }
            for grapheme in word.graphemes(true) {
                if !row.is_empty() && row.len()+grapheme.len() > width { rows.push(row); row=String::new(); }
                row.push_str(grapheme);
            }
        }
        rows.push(row);
    }
    if rows.is_empty() { rows.push(String::new()); }
    rows
}
pub fn clean(text: &str) -> String {
    text.chars().flat_map(|c| if c.is_control() && c != '\n' { c.escape_default().collect::<Vec<_>>() } else { vec![c] }).collect()
}
pub fn init(color: Color, no_color: bool, ascii: bool, json: bool) { let _ = THEME.set(Theme::detect(color,no_color,ascii,json)); }
pub fn theme() -> &'static Theme { THEME.get_or_init(|| Theme::detect(Color::Auto,false,false,false)) }
pub fn heading(text: impl Display) { println!("{}",theme().heading(&text.to_string())); }
#[allow(dead_code)]
pub fn divider(len: usize) { println!("{}",theme().paint(&theme().divider(len),Tone::Muted,false)); }
#[allow(dead_code)]
pub fn info(text: impl Display) { println!("{}",theme().paint(&wrap(&clean(&text.to_string()),theme().width).join("\n"),Tone::Info,false)); }
pub fn field(label: &str, value: impl Display) { println!("{}",theme().field(label,&value.to_string())); }
pub fn table(headers: &[&str], rows: Vec<Vec<String>>) { if !rows.is_empty() { println!("{}",theme().table(headers,&rows)); } }
pub fn note(text: impl Display) { println!("{}",theme().paint(&wrap(&clean(&text.to_string()),theme().width).join("\n"),Tone::Muted,false)); }
pub fn line(text: impl Display) { println!("{}",wrap(&clean(&text.to_string()),theme().width).join("\n")); }
pub fn warning(text: impl Display) { println!("{}",theme().paint(&format!("! {}",wrap(&clean(&text.to_string()),theme().width.saturating_sub(2).max(1)).join("\n  ")),Tone::Warning,false)); }
pub fn check(label: &str, passed: bool, detail: impl Display) {
    let tone=if passed { Tone::Success } else { Tone::Warning };
    let status=format!("{} {label}",theme().symbol(tone));
    println!("{}",theme().paint(&status,tone,false)); field("Detail",detail);
}
pub fn gate(label: &str, passed: bool, detail: impl Display) {
    let tone=if passed { Tone::Success } else { Tone::Error };
    println!("{}",theme().paint(&format!("{} {}",theme().symbol(tone),clean(label)),tone,false)); field("Detail",detail);
}
pub fn activity(label: &str, active: bool) {
    let status=match (theme().unicode,active) { (true,true)=>"● Online",(true,false)=>"○ Offline",(false,true)=>"Online",(false,false)=>"Offline" };
    let rendered=theme().field(label,status);
    println!("{}",rendered.replace(status,&theme().paint(status,if active { Tone::Success } else { Tone::Muted },false)));
}
pub fn error(message: &str) { eprintln!("{}",theme().error(ulvo_services::redact(message).trim_end())); }
fn find_two_column_gap(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    while i < n && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= n {
        return None;
    }
    while i < n && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    while i < n {
        if bytes[i] == b' ' {
            let start = i;
            while i < n && bytes[i] == b' ' {
                i += 1;
            }
            if (i - start) >= 2 && i < n && !bytes[i].is_ascii_whitespace() {
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
    None
}

pub fn wrap_help_line(line: &str, width: usize) -> Vec<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return vec![line.to_string()];
    }
    if line.ends_with(':') || line.starts_with("Usage:") {
        return wrap(line, width);
    }
    let leading_spaces = line.chars().take_while(|c| c.is_ascii_whitespace()).count();
    if let Some(desc_col) = find_two_column_gap(line) {
        let avail = width.saturating_sub(desc_col);
        if width >= 40 && avail >= 15 {
            let col1 = &line[..desc_col];
            let col2 = line[desc_col..].trim();
            let wrapped_desc = wrap(col2, avail);
            if wrapped_desc.is_empty() {
                return vec![col1.trim_end().to_string()];
            }
            let mut res = vec![format!("{}{}", col1, wrapped_desc[0].trim_end())];
            let indent = " ".repeat(desc_col);
            for cont in wrapped_desc.iter().skip(1) {
                res.push(format!("{}{}", indent, cont.trim()));
            }
            return res;
        }
    }
    let indent_len = leading_spaces.min(width.saturating_sub(10));
    let indent = " ".repeat(indent_len);
    let avail = width.saturating_sub(indent_len).max(1);
    let wrapped = wrap(trimmed, avail);
    let mut res = Vec::with_capacity(wrapped.len());
    for (idx, l) in wrapped.into_iter().enumerate() {
        if idx == 0 {
            res.push(format!("{}{}", " ".repeat(leading_spaces.min(width)), l.trim()));
        } else {
            res.push(format!("{}{}", indent, l.trim()));
        }
    }
    res
}

pub fn clap_message(text: &str, stderr: bool) {
    let text=clean(&if stderr { ulvo_services::redact(text) } else { text.to_string() });
    let t=theme(); let rendered=text.lines().enumerate().map(|(i,line)| {
        if stderr && i==0 { t.paint(&wrap_help_line(line,t.width).join("\n"),Tone::Error,true) }
        else if line.ends_with(':') || line.starts_with("Usage:") { t.paint(&wrap_help_line(line,t.width).join("\n"),Tone::Heading,stderr) }
        else { wrap_help_line(line,t.width).join("\n") }
    }).collect::<Vec<String>>().join("\n");
    if stderr { eprintln!("{rendered}"); } else { println!("{rendered}"); }
}

#[cfg(windows)]
mod terminal {
    use std::ffi::c_void;
    #[repr(C)] struct Coord { x:i16,y:i16 }
    #[repr(C)] struct Rect { left:i16,top:i16,right:i16,bottom:i16 }
    #[repr(C)] struct Info { size:Coord,cursor:Coord,attributes:u16,window:Rect,maximum:Coord }
    extern "system" {
        fn GetStdHandle(id:u32)->*mut c_void;
        fn GetConsoleMode(handle:*mut c_void,mode:*mut u32)->i32;
        fn SetConsoleMode(handle:*mut c_void,mode:u32)->i32;
        fn GetConsoleOutputCP()->u32;
        fn GetConsoleScreenBufferInfo(handle:*mut c_void,info:*mut Info)->i32;
    }
    pub fn ansi(stderr:bool)->bool {
        unsafe {
            let mut mode=0;
            let ok = GetConsoleMode(GetStdHandle(if stderr { -12i32 as u32 } else { -11i32 as u32 }),&mut mode)!=0;
            (ok && mode & 4 != 0)
                || std::env::var_os("WT_SESSION").is_some()
                || std::env::var("TERM").is_ok_and(|t| t != "dumb")
        }
    }
    pub fn enable_vt() {
        unsafe {
            for id in [-11i32 as u32, -12i32 as u32] {
                let h = GetStdHandle(id);
                let mut mode = 0;
                if GetConsoleMode(h, &mut mode) != 0 {
                    let _ = SetConsoleMode(h, mode | 4);
                }
            }
        }
    }
    pub fn utf8()->bool {
        (unsafe { GetConsoleOutputCP() == 65001 })
            || std::env::var_os("WT_SESSION").is_some()
            || std::env::var("TERM_PROGRAM").is_ok_and(|p| p == "vscode" || p == "cursor")
            || std::env::var("TERM").is_ok_and(|t| {
                t.contains("xterm") || t.contains("alacritty") || t.contains("kitty") || t.contains("wezterm")
            })
    }
    pub fn width()->usize {
        if let Some(n)=std::env::var("COLUMNS").ok().and_then(|s|s.parse().ok()) { return n; }
        unsafe { let mut info:Info=std::mem::zeroed(); if GetConsoleScreenBufferInfo(GetStdHandle(-11i32 as u32),&mut info)!=0 { return (info.window.right-info.window.left+1).max(1) as usize; } }
        80
    }
}
#[cfg(not(windows))]
mod terminal {
    pub fn ansi(_:bool)->bool { std::env::var("TERM").is_ok_and(|t|t!="dumb") }
    pub fn enable_vt() {}
    pub fn utf8()->bool {
        ["LC_ALL","LC_CTYPE","LANG"].iter().find_map(|k|std::env::var(k).ok().filter(|s|!s.is_empty())).is_some_and(|s|s.to_ascii_lowercase().contains("utf"))
            || std::env::var_os("WT_SESSION").is_some()
            || std::env::var("TERM_PROGRAM").is_ok_and(|p| p == "vscode" || p == "cursor")
    }
    pub fn width()->usize { std::env::var("COLUMNS").ok().and_then(|s|s.parse().ok()).unwrap_or(80) }
}

#[cfg(test)] mod tests {
    use super::*;
    fn plain(width:usize)->Theme { Theme{stdout_color:false,stderr_color:false,unicode:false,width} }
    #[test] fn terminal_and_color_policy() {
        assert!(Theme::policy(Color::Auto,false,true,true));
        assert!(!Theme::policy(Color::Auto,false,false,true));
        assert!(!Theme::policy(Color::Auto,false,true,false));
        assert!(Theme::policy(Color::Always,false,false,false));
        for color in [Color::Auto,Color::Always,Color::Never] { assert!(!Theme::policy(color,true,true,true)); }
        assert!(!Theme::policy(Color::Never,false,true,true));
        let t=Theme{stdout_color:true,stderr_color:false,..plain(80)};
        assert_eq!(t.paint("Done",Tone::Success,false),"\x1b[32mDone\x1b[0m");
        assert_eq!(t.paint("Info",Tone::Info,false),"\x1b[34mInfo\x1b[0m");
        assert!(!t.paint("Fail",Tone::Error,true).contains('\x1b'));
        assert_eq!(plain(20).divider(10), "----------");
        assert_eq!(Theme{unicode:true,..plain(20)}.divider(10), "──────────");
    }
    #[test] fn symbols_errors_and_untrusted_controls() {
        let t=plain(80);assert!(t.error("runtime unavailable").starts_with("X runtime unavailable"));
        assert!(t.error("runtime unavailable").contains("ulvo --help"));
        assert!(!t.field("Path","x\x1b[31m").contains('\x1b'));
        assert_eq!(t.symbol(Tone::Success),"OK");assert_eq!(Theme{unicode:true,..t}.symbol(Tone::Success),"✓");
    }
    #[test] fn narrow_paths_keep_graphemes_and_values() {
        let value="E:/开发/Ωe\u{301}/very-long-name/file.py";
        let lines=wrap(value,10);assert_eq!(lines.concat(),value);
        assert!(!lines.iter().any(|s|s.starts_with('\u{301}')));
        let rendered=plain(28).field("Environment Path",value);
        assert!(rendered.starts_with("  Environment Path\n"));
        assert!(!rendered.contains('\x1b'));
        let table=plain(28).table(&["Project","Path"],&[vec!["Ω".into(),value.into()]]);
        assert!(table.contains("  Path\n"));
    }
    #[test] fn json_escaping_preserves_unicode_and_never_adds_ansi() {
        let value=serde_json::json!({"path":"E:/开发/Ωe\u{301}/🦀", "size":123.45,"ready":true});
        let original=value.to_string();let escaped=ascii_json(&original);
        assert!(escaped.is_ascii());assert!(escaped.contains("\\u"));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&escaped).unwrap(),value);
        assert!(!escaped.contains('\x1b'));
    }
    #[test] fn help_line_hanging_indent_and_narrow_widths() {
        let opt = "      --color <COLOR>              Color policy (auto, always, never); NO_COLOR takes precedence [default: auto] [possible values: auto, always, never]";
        let lines80 = wrap_help_line(opt, 80);
        assert!(lines80.len() > 1);
        assert!(lines80.iter().all(|l| l.len() <= 80));
        assert!(lines80[1].starts_with("                                   "));

        let cmd = "  inventory      List detected tools; probe versions only with --verify [aliases: tools]";
        let lines60 = wrap_help_line(cmd, 60);
        assert!(lines60.len() > 1);
        assert!(lines60.iter().all(|l| l.len() <= 60));
        assert!(lines60[1].starts_with("                 "));

        for w in [120, 80, 60, 40, 28] {
            let wrapped = wrap_help_line(opt, w);
            for l in &wrapped {
                assert!(l.len() <= w, "Line exceeded width {}: '{}' (len {})", w, l, l.len());
            }
        }
    }
}
