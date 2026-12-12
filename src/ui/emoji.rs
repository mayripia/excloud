use eframe::egui::Color32;

// Apple emoji set served as a fast CDN of PNGs; egui cannot rasterize color
// emoji fonts, so sequences are drawn as small inline images instead.
pub const CDN_BASE: &str =
    "https://cdn.jsdelivr.net/npm/emoji-datasource-apple@15.1.2/img/apple/64";

pub struct Chunk<'a> {
    pub text: &'a str,
    pub slug: Option<String>,
}

pub fn has_emoji(text: &str) -> bool {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        if is_base(chars[i].1) || is_presentation_start_char(&chars, i) {
            return true;
        }
        i += 1;
    }
    false
}

pub fn chunks(text: &str) -> Vec<Chunk<'_>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut text_start = 0;
    while i < chars.len() {
        if is_base(chars[i].1) || is_presentation_start_char(&chars, i) {
            if text_start < i {
                let from = chars[text_start].0;
                let to = chars[i].0;
                if from < to {
                    out.push(Chunk {
                        text: &text[from..to],
                        slug: None,
                    });
                }
            }
            let start = i;
            i = consume_sequence(&chars, i);
            let from = chars[start].0;
            let to = if i < chars.len() { chars[i].0 } else { text.len() };
            let sequence = &text[from..to];
            out.push(Chunk {
                text: sequence,
                slug: Some(slug(sequence)),
            });
            text_start = i;
        } else {
            i += 1;
        }
    }
    if text_start < chars.len() {
        let from = chars[text_start].0;
        if from < text.len() {
            out.push(Chunk {
                text: &text[from..],
                slug: None,
            });
        }
    }
    out
}

pub fn placeholder_color(slug: &str) -> Color32 {
    let hash = slug
        .bytes()
        .fold(2166136261u32, |acc, b| (acc ^ b as u32).wrapping_mul(16777619));
    const PALETTE: [[u8; 3]; 6] = [
        [255, 214, 102],
        [255, 173, 186],
        [163, 216, 255],
        [186, 230, 183],
        [214, 196, 255],
        [255, 204, 163],
    ];
    let c = PALETTE[(hash as usize) % PALETTE.len()];
    Color32::from_rgb(c[0], c[1], c[2])
}

fn is_base(c: char) -> bool {
    matches!(
        c as u32,
        0x1F000..=0x1FAFF
            | 0x2600..=0x27BF
            | 0x2B00..=0x2BFF
            | 0x2300..=0x23FF
            | 0x2E80..=0x2EFF
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
            | 0x2139
    )
}

fn is_presentation_start_char(chars: &[(usize, char)], i: usize) -> bool {
    let c = chars[i].1;
    let next = chars.get(i + 1).map(|(_, c)| *c);
    let after = chars.get(i + 2).map(|(_, c)| *c);
    match c as u32 {
        0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2194..=0x21AA => {
            next == Some('\u{FE0F}')
        }
        _ => {
            matches!(c, '0'..='9' | '#' | '*')
                && (next == Some('\u{FE0F}') || next == Some('\u{20E3}'))
                && (next == Some('\u{20E3}') || after == Some('\u{20E3}'))
        }
    }
}

fn consume_sequence(chars: &[(usize, char)], mut i: usize) -> usize {
    let first = chars[i].1;
    i += 1;
    i = skip_variation(chars, i);
    i = skip_skin(chars, i);
    if matches!(first, '0'..='9' | '#' | '*') {
        while i < chars.len() && matches!(chars[i].1, '\u{FE0F}' | '\u{20E3}') {
            i += 1;
        }
    }
    if (0x1F1E6..=0x1F1FF).contains(&(first as u32))
        && i < chars.len()
        && (0x1F1E6..=0x1F1FF).contains(&(chars[i].1 as u32))
    {
        i += 1;
    }
    loop {
        if i < chars.len() && chars[i].1 == '\u{200D}' {
            let next = chars.get(i + 1).map(|(_, c)| *c);
            if next.is_some_and(|c| is_base(c) || is_presentation_start_char(chars, i + 1)) {
                i += 2;
                i = skip_variation(chars, i);
                i = skip_skin(chars, i);
                continue;
            }
        }
        break;
    }
    // Flag tag sequences (subdivision flags) use private-use tag characters.
    while i < chars.len() && ('\u{E0020}'..='\u{E007F}').contains(&chars[i].1) {
        i += 1;
    }
    i
}

fn skip_variation(chars: &[(usize, char)], mut i: usize) -> usize {
    while i < chars.len() && matches!(chars[i].1, '\u{FE0E}' | '\u{FE0F}') {
        i += 1;
    }
    i
}

fn skip_skin(chars: &[(usize, char)], mut i: usize) -> usize {
    while i < chars.len() && ('\u{1F3FB}'..='\u{1F3FF}').contains(&chars[i].1) {
        i += 1;
    }
    i
}

fn slug(sequence: &str) -> String {
    sequence
        .chars()
        .map(|c| format!("{:x}", c as u32))
        .collect::<Vec<_>>()
        .join("-")
}

#[allow(dead_code)]
pub fn slug_to_alt(slug: &str) -> String {
    let mut out = String::new();
    for part in slug.split('-') {
        if let Ok(cp) = u32::from_str_radix(part, 16) {
            if let Some(c) = char::from_u32(cp) {
                out.push(c);
            }
        }
    }
    out
}
