//! Emoji shortcode lookup and replacement for Markdown text nodes.

/// Look up a Typora/GitHub-style emoji shortcode (without surrounding colons).
pub fn lookup_emoji(code: &str) -> Option<&'static str> {
    match code {
        "smile" => Some("😄"),
        "grinning" => Some("😀"),
        "joy" => Some("😂"),
        "wink" => Some("😉"),
        "blush" => Some("😊"),
        "heart_eyes" => Some("😍"),
        "thinking" => Some("🤔"),
        "sunglasses" => Some("😎"),
        "sob" => Some("😭"),
        "sweat_smile" => Some("😅"),
        "rofl" => Some("🤣"),
        "thumbsup" | "+1" => Some("👍"),
        "thumbsdown" | "-1" => Some("👎"),
        "clap" => Some("👏"),
        "wave" => Some("👋"),
        "ok_hand" => Some("👌"),
        "pray" => Some("🙏"),
        "muscle" => Some("💪"),
        "eyes" => Some("👀"),
        "heart" => Some("❤️"),
        "broken_heart" => Some("💔"),
        "sparkles" => Some("✨"),
        "star" => Some("⭐"),
        "star2" => Some("🌟"),
        "fire" => Some("🔥"),
        "zap" => Some("⚡"),
        "100" => Some("💯"),
        "tada" => Some("🎉"),
        "confetti_ball" => Some("🎊"),
        "rocket" => Some("🚀"),
        "bulb" => Some("💡"),
        "memo" => Some("📝"),
        "book" => Some("📖"),
        "books" => Some("📚"),
        "bookmark" => Some("🔖"),
        "link" => Some("🔗"),
        "paperclip" => Some("📎"),
        "pushpin" => Some("📌"),
        "calendar" => Some("📆"),
        "clock1" => Some("🕐"),
        "hourglass" => Some("⏳"),
        "warning" => Some("⚠️"),
        "no_entry" => Some("⛔"),
        "x" => Some("❌"),
        "white_check_mark" => Some("✅"),
        "heavy_check_mark" => Some("✔️"),
        "question" => Some("❓"),
        "exclamation" => Some("❗"),
        "info" | "information_source" => Some("ℹ️"),
        "bug" => Some("🐛"),
        "wrench" => Some("🔧"),
        "hammer" => Some("🔨"),
        "gear" => Some("⚙️"),
        "lock" => Some("🔒"),
        "unlock" => Some("🔓"),
        "key" => Some("🔑"),
        "mag" => Some("🔍"),
        "package" => Some("📦"),
        "art" => Some("🎨"),
        "musical_note" => Some("🎵"),
        "headphones" => Some("🎧"),
        "coffee" => Some("☕"),
        "pizza" => Some("🍕"),
        "sun" | "sunny" => Some("☀️"),
        "moon" => Some("🌙"),
        "cloud" => Some("☁️"),
        "rainbow" => Some("🌈"),
        "earth_asia" => Some("🌏"),
        "computer" => Some("💻"),
        "keyboard" => Some("⌨️"),
        "file_folder" => Some("📁"),
        "page_facing_up" => Some("📄"),
        "chart_with_upwards_trend" => Some("📈"),
        "bar_chart" => Some("📊"),
        "checkered_flag" => Some("🏁"),
        "triangular_flag_on_post" => Some("🚩"),
        "bell" => Some("🔔"),
        "speech_balloon" => Some("💬"),
        "thought_balloon" => Some("💭"),
        _ => None,
    }
}

/// Segment of text after scanning for `:shortcode:` emoji tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextOrEmoji<'a> {
    /// Regular text slice.
    Text(&'a str),
    /// Recognized emoji shortcode and its Unicode glyph.
    Emoji {
        /// Shortcode without colons.
        shortcode: &'a str,
        /// Unicode emoji.
        unicode: &'static str,
    },
}

/// Split a plain text node into alternating text and recognized emoji shortcodes.
pub fn split_emoji_shortcodes(text: &str) -> Vec<TextOrEmoji<'_>> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut cursor = 0usize;
    let mut plain_start = 0usize;

    while cursor < bytes.len() {
        if bytes[cursor] == b':'
            && let Some(rel_end) = text[cursor + 1..].find(':')
        {
            let candidate = &text[cursor + 1..cursor + 1 + rel_end];
            if !candidate.is_empty()
                && candidate
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'+' || b == b'-')
                && let Some(unicode) = lookup_emoji(candidate)
            {
                if plain_start < cursor {
                    out.push(TextOrEmoji::Text(&text[plain_start..cursor]));
                }
                out.push(TextOrEmoji::Emoji {
                    shortcode: candidate,
                    unicode,
                });
                cursor = cursor + 1 + rel_end + 1;
                plain_start = cursor;
                continue;
            }
        }
        cursor += 1;
    }

    if plain_start < text.len() {
        out.push(TextOrEmoji::Text(&text[plain_start..]));
    }
    out
}
