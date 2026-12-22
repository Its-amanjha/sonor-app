//! Line icons on a 24 point grid, all with the same stroke, and the small coloured program tiles.

use rune::{Color, El, Icon, TextStyle, icon, row, text};

macro_rules! icons {
    ($($name:ident = $id:literal, $body:literal;)*) => {$(
        pub static $name: Icon = Icon {
            name: concat!("sonor-", $id), view: 24.0,
            body: concat!(r#"<g fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">"#, $body, "</g>"),
        };
    )*};
}

icons! {
    LOGO = "logo", r#"<path d="M3 10v4M7.5 6.5v11M12 3v18M16.5 7.5v9M21 10v4" stroke-width="2.7"/>"#;
    MINIMIZE = "minimize", r#"<path d="M7 12h10"/>"#;
    CLOSE = "close", r#"<path d="M7 7l10 10M17 7L7 17"/>"#;
    SEARCH = "search", r#"<circle cx="11" cy="11" r="6"/><path d="M16 16l4 4"/>"#;
    MIC = "mic", r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3"/>"#;
    NOTE = "note", r#"<path d="M6 4h12v16H6zM9 9h6M9 13h6"/>"#;
    CODE = "code", r#"<path d="M9 7l-5 5 5 5M15 7l5 5-5 5"/>"#;
    CHAT = "chat", r#"<path d="M4 5h16v11h-9l-4 4v-4H4z"/>"#;
    MAIL = "mail", r#"<path d="M3 6h18v12H3zM3 7l9 7 9-7"/>"#;
    GLOBE = "globe", r#"<circle cx="12" cy="12" r="8"/><path d="M4 12h16M12 4c5 5 5 11 0 16-5-5-5-11 0-16"/>"#;
    SPELLING = "spelling", r#"<path d="M5 6V4h14v2M12 4v16M9 20h6"/>"#;
    HOME = "home", r#"<path d="M4 11l8-7 8 7v9h-5v-6H9v6H4z"/>"#;
    DAY = "day", r#"<path d="M4 6h16v14H4zM4 10h16M8 3v4M16 3v4"/>"#;
    SLIDERS = "sliders", r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>"#;
}

const BLUE: u32 = 0x2f7de1;
const PURPLE: u32 = 0x8e3f96;
const RED: u32 = 0xd8472c;
const ORANGE: u32 = 0xc97512;
const INDIGO: u32 = 0x5b55c9;
const GREY: u32 = 0x66666f;

const LETTER: TextStyle = TextStyle::new(13.0, 600.0).lh(16.0);

fn tile(image: &'static Icon, color: u32, size: f32) -> El {
    plate(color, size).child(icon(image, size * 0.62).color(Color::WHITE))
}

fn plate(color: u32, size: f32) -> El {
    row().size(size, size).shrink_by(0.0).radius(size * 0.27).center().fill(Color::srgb(color))
}

/// Windows reports programs as "Code.exe". This is the name people know.
pub fn app_name(raw: &str) -> String {
    let raw = raw.trim();
    let stem = raw.rsplit_once('.').filter(|(_, ext)| ext.eq_ignore_ascii_case("exe")).map_or(raw, |(stem, _)| stem);
    match stem.to_lowercase().as_str() {
        "code" => "VS Code".into(),
        "msedge" => "Edge".into(),
        "olk" => "Outlook".into(),
        "winword" => "Word".into(),
        "powerpnt" => "PowerPoint".into(),
        "explorer" => "File Explorer".into(),
        "windowsterminal" => "Terminal".into(),
        _ => {
            let mut letters = stem.chars();
            letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
        }
    }
}

/// A tile for the program a dictation was typed in. `name` comes from [`app_name`].
pub fn app_tile_sized(name: &str, size: f32) -> El {
    match name.to_lowercase().as_str() {
        "" => tile(&MIC, GREY, size),
        "notepad" | "word" | "onenote" | "notion" | "obsidian" => tile(&NOTE, BLUE, size),
        "vs code" | "cursor" | "terminal" | "devenv" | "zed" => tile(&CODE, INDIGO, size),
        "slack" | "discord" | "whatsapp" | "teams" | "ms-teams" | "telegram" => tile(&CHAT, PURPLE, size),
        "outlook" | "thunderbird" => tile(&MAIL, BLUE, size),
        "chrome" | "edge" | "firefox" | "brave" | "arc" | "opera" => tile(&GLOBE, RED, size),
        "sonor" => tile(&MIC, GREY, size),
        _ => {
            const COLORS: [u32; 5] = [BLUE, ORANGE, PURPLE, INDIGO, RED];
            let pick = name.bytes().map(usize::from).sum::<usize>() % COLORS.len();
            let first = name.chars().next().unwrap_or('?').to_string();
            plate(COLORS[pick], size).child(text(first).font(LETTER).color(Color::WHITE))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::app_name;

    #[test]
    fn program_files_get_the_names_people_know() {
        assert_eq!(["Code.exe", "Notepad.exe", "msedge.EXE", "slack", "VS Code", ""].map(app_name),
            ["VS Code", "Notepad", "Edge", "Slack", "VS Code", ""]);
    }
}
