const MAX_CLEANED_CHARS: usize = 4_000;
const SOFT_SENTENCE_MAX_CHARS: usize = 220;

pub fn clean_for_speech(raw: &str) -> String {
    let without_tags = strip_sparky_blocks(raw);
    let without_fences = replace_fenced_code_blocks(&without_tags);

    let mut lines = Vec::new();
    for line in without_fences.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_markdown_rule_or_table_divider(trimmed) {
            continue;
        }
        let stripped = strip_line_prefixes(trimmed);
        let inline = clean_inline_markdown(&stripped);
        let final_line = inline.trim();
        if !final_line.is_empty() {
            lines.push(final_line.to_owned());
        }
    }

    let joined = lines.join(" ");
    let collapsed = collapse_whitespace(&joined);
    if collapsed.chars().count() > MAX_CLEANED_CHARS {
        collapsed.chars().take(MAX_CLEANED_CHARS).collect()
    } else {
        collapsed
    }
}

pub fn split_sentences(cleaned: &str) -> Vec<String> {
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let mut sentences = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = trimmed.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let ch = chars[i];
        current.push(ch);

        let is_terminal = matches!(ch, '.' | '!' | '?');
        let next_is_boundary = i + 1 >= len || chars[i + 1].is_whitespace();
        let prev_is_digit = i > 0 && chars[i - 1].is_ascii_digit();
        let next_is_digit = i + 1 < len && chars[i + 1].is_ascii_digit();

        if is_terminal && next_is_boundary && !(ch == '.' && prev_is_digit && next_is_digit) {
            push_chunked_sentence(&mut sentences, &current);
            current.clear();
        }
        i += 1;
    }

    if !current.trim().is_empty() {
        push_chunked_sentence(&mut sentences, &current);
    }

    sentences
}

fn push_chunked_sentence(out: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    if trimmed.chars().count() <= SOFT_SENTENCE_MAX_CHARS {
        out.push(trimmed.to_owned());
        return;
    }
    let mut buf = String::new();
    for word in trimmed.split_whitespace() {
        if !buf.is_empty() && buf.len() + 1 + word.len() > SOFT_SENTENCE_MAX_CHARS {
            out.push(buf.trim().to_owned());
            buf.clear();
        }
        if !buf.is_empty() {
            buf.push(' ');
        }
        buf.push_str(word);
        if (word.ends_with(',') || word.ends_with(';') || word.ends_with(':'))
            && buf.len() >= SOFT_SENTENCE_MAX_CHARS / 2
        {
            out.push(buf.trim().to_owned());
            buf.clear();
        }
    }
    if !buf.trim().is_empty() {
        out.push(buf.trim().to_owned());
    }
}

fn strip_sparky_blocks(input: &str) -> String {
    let mut text = input.to_owned();
    for (open, close) in [
        ("[SPARKY_ALL_CHATS_CONTEXT]", "[/SPARKY_ALL_CHATS_CONTEXT]"),
        ("[SPARKY_SIMPLE_CHAT]", "[/SPARKY_SIMPLE_CHAT]"),
    ] {
        while let Some(start) = text.find(open) {
            if let Some(rel_end) = text[start..].find(close) {
                let end = start + rel_end + close.len();
                text.replace_range(start..end, " ");
            } else {
                text.replace_range(start..start + open.len(), " ");
            }
        }
    }

    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(idx) = rest.find("[SPARKY_") {
        out.push_str(&rest[..idx]);
        let after = &rest[idx..];
        if let Some(close_bracket) = after.find(']') {
            rest = &after[close_bracket + 1..];
        } else {
            out.push_str(after);
            rest = "";
            break;
        }
    }
    out.push_str(rest);

    let mut final_out = String::with_capacity(out.len());
    let mut rest2 = out.as_str();
    while let Some(idx) = rest2.find("[/SPARKY_") {
        final_out.push_str(&rest2[..idx]);
        let after = &rest2[idx..];
        if let Some(close_bracket) = after.find(']') {
            rest2 = &after[close_bracket + 1..];
        } else {
            final_out.push_str(after);
            rest2 = "";
            break;
        }
    }
    final_out.push_str(rest2);
    final_out
}

fn replace_fenced_code_blocks(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_fence = false;
    let mut emitted_placeholder = false;

    for line in input.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if in_fence {
                in_fence = false;
                emitted_placeholder = false;
            } else {
                in_fence = true;
                if !emitted_placeholder {
                    out.push_str(" code snippet. ");
                    emitted_placeholder = true;
                }
            }
            continue;
        }
        if !in_fence {
            out.push_str(line);
            out.push('\n');
        }
    }

    out
}

fn is_markdown_rule_or_table_divider(trimmed: &str) -> bool {
    trimmed.len() >= 3
        && trimmed
            .chars()
            .all(|c| matches!(c, '-' | '*' | '_' | '=' | '|' | ':' | ' '))
}

fn strip_line_prefixes(line: &str) -> String {
    let mut s = line.trim_start();
    while let Some(rest) = s.strip_prefix('>') {
        s = rest.trim_start();
    }
    let hashes = s.bytes().take_while(|b| *b == b'#').count();
    if hashes > 0 && hashes <= 6 && s.as_bytes().get(hashes) == Some(&b' ') {
        s = s[hashes + 1..].trim_start();
    }
    if let Some(rest) = s
        .strip_prefix("- ")
        .or_else(|| s.strip_prefix("* "))
        .or_else(|| s.strip_prefix("+ "))
    {
        s = rest.trim_start();
    } else {
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0
            && digits <= 3
            && (s[digits..].starts_with(". ") || s[digits..].starts_with(") "))
        {
            s = s[digits + 2..].trim_start();
        }
    }
    if let Some(rest) = s
        .strip_prefix("[ ] ")
        .or_else(|| s.strip_prefix("[x] "))
        .or_else(|| s.strip_prefix("[X] "))
    {
        s = rest.trim_start();
    }
    s.to_owned()
}

fn clean_inline_markdown(input: &str) -> String {
    let links_cleaned = replace_markdown_links(input);
    let urls_cleaned = replace_raw_urls(&links_cleaned);
    let mut out = String::with_capacity(urls_cleaned.len());
    for ch in urls_cleaned.chars() {
        match ch {
            '`' | '*' | '~' => {}
            '|' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out.replace("__", "")
}

fn replace_markdown_links(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(open_bracket) = rest.find('[') {
        let is_image = open_bracket > 0 && rest.as_bytes()[open_bracket - 1] == b'!';
        let prefix_end = if is_image {
            open_bracket - 1
        } else {
            open_bracket
        };
        out.push_str(&rest[..prefix_end]);
        let after_bracket = &rest[open_bracket + 1..];
        if let Some(close_bracket) = after_bracket.find("](") {
            let label = &after_bracket[..close_bracket];
            let after_paren = &after_bracket[close_bracket + 2..];
            if let Some(close_paren) = after_paren.find(')') {
                if !is_image && !label.trim().is_empty() {
                    out.push_str(label.trim());
                }
                rest = &after_paren[close_paren + 1..];
                continue;
            }
        }
        out.push_str(&rest[prefix_end..=open_bracket]);
        rest = after_bracket;
    }

    out.push_str(rest);
    out
}

fn replace_raw_urls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for (idx, token) in input.split_whitespace().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        let cleaned_token = token.trim_matches(|c: char| matches!(c, '<' | '>' | '(' | ')'));
        if cleaned_token.starts_with("http://") || cleaned_token.starts_with("https://") {
            let trailing_punct = token
                .chars()
                .last()
                .filter(|c| matches!(c, '.' | ',' | '!' | '?' | ';' | ':'));
            out.push_str("a link");
            if let Some(p) = trailing_punct {
                out.push(p);
            }
        } else {
            out.push_str(token);
        }
    }
    out
}

fn collapse_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_space = true;
    for ch in input.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::{clean_for_speech, split_sentences};

    #[test]
    fn cleans_markdown_code_blocks_urls_and_sparky_tags() {
        let input = concat!(
            "[SPARKY_ALL_CHATS_CONTEXT]secret context[/SPARKY_ALL_CHATS_CONTEXT]\n",
            "[SPARKY_META]## Build Update\n",
            "- **All tests passed** in `agent-core`!\n",
            "- See [PR #34](https://github.com/ZulaDDSH/DarkHorse/pull/34) or https://example.com/logs.\n",
            "```rust\nfn main() { println!(\"hi\"); }\n```\n",
            "Ready to ship."
        );
        let cleaned = clean_for_speech(input);
        assert!(!cleaned.contains("SPARKY_"));
        assert!(!cleaned.contains("secret context"));
        assert!(!cleaned.contains("println"));
        assert!(!cleaned.contains("https://"));
        assert!(!cleaned.contains("**"));
        assert!(!cleaned.contains('`'));
        assert!(cleaned.contains("Build Update"));
        assert!(cleaned.contains("All tests passed in agent-core!"));
        assert!(cleaned.contains("PR #34"));
        assert!(cleaned.contains("a link."));
        assert!(cleaned.contains("code snippet."));
        assert!(cleaned.contains("Ready to ship."));
    }

    #[test]
    fn splits_sentences_without_breaking_version_numbers() {
        let sentences = split_sentences("DarkHorse v0.1.3 is live! Ready to test? Let's go.");
        assert_eq!(
            sentences,
            vec!["DarkHorse v0.1.3 is live!", "Ready to test?", "Let's go."]
        );
    }
}
