#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TruncatedOutput {
    pub content: String,
    pub truncated: bool,
    pub total_bytes: usize,
    pub total_lines: usize,
}

pub fn truncate_head_tail(text: &str, max_bytes: usize, max_lines: usize) -> TruncatedOutput {
    let total_bytes = text.len();
    let lines: Vec<&str> = text.lines().collect();
    let total_lines = lines.len();

    if total_bytes <= max_bytes && total_lines <= max_lines {
        return TruncatedOutput {
            content: text.to_owned(),
            truncated: false,
            total_bytes,
            total_lines,
        };
    }

    if max_bytes == 0 || max_lines == 0 {
        return TruncatedOutput {
            content: String::new(),
            truncated: true,
            total_bytes,
            total_lines,
        };
    }

    if total_lines > 1 && max_lines >= 2 {
        let head_line_budget = max_lines / 2;
        let tail_line_budget = max_lines.saturating_sub(head_line_budget);

        let mut head_count = head_line_budget.min(total_lines);
        let mut tail_count = tail_line_budget.min(total_lines.saturating_sub(head_count));

        loop {
            let omitted_lines = total_lines.saturating_sub(head_count + tail_count);
            let head_str = lines[..head_count].join("\n");
            let tail_str = lines[total_lines - tail_count..].join("\n");
            let kept_bytes = head_str.len().saturating_add(tail_str.len());
            let omitted_bytes = total_bytes.saturating_sub(kept_bytes);
            let marker = format!("... [omitted {omitted_lines} lines / {omitted_bytes} bytes] ...");

            let candidate = match (head_str.is_empty(), tail_str.is_empty()) {
                (false, false) => format!("{head_str}\n{marker}\n{tail_str}"),
                (false, true) => format!("{head_str}\n{marker}"),
                (true, false) => format!("{marker}\n{tail_str}"),
                (true, true) => marker,
            };

            if candidate.len() <= max_bytes {
                return TruncatedOutput {
                    content: candidate,
                    truncated: true,
                    total_bytes,
                    total_lines,
                };
            }

            if head_count == 0 && tail_count == 0 {
                break;
            }
            if head_count >= tail_count && head_count > 0 {
                head_count -= 1;
            } else {
                tail_count = tail_count.saturating_sub(1);
            }
        }
    }

    let marker = format!("... [omitted {total_bytes} bytes] ...");
    if max_bytes <= marker.len() {
        let cut = floor_char_boundary(text, max_bytes);
        return TruncatedOutput {
            content: text[..cut].to_owned(),
            truncated: true,
            total_bytes,
            total_lines,
        };
    }

    let remaining = max_bytes - marker.len();
    let head_budget = remaining / 2;
    let tail_budget = remaining - head_budget;
    let head_end = floor_char_boundary(text, head_budget);
    let tail_start = ceil_char_boundary(text, total_bytes.saturating_sub(tail_budget));
    let omitted_bytes = total_bytes.saturating_sub(head_end + (total_bytes - tail_start));
    let exact_marker = format!("... [omitted {omitted_bytes} bytes] ...");

    let content = if head_end + exact_marker.len() + (total_bytes - tail_start) <= max_bytes {
        format!("{}{exact_marker}{}", &text[..head_end], &text[tail_start..])
    } else {
        let cut = floor_char_boundary(text, max_bytes);
        text[..cut].to_owned()
    };

    TruncatedOutput {
        content,
        truncated: true,
        total_bytes,
        total_lines,
    }
}

fn floor_char_boundary(s: &str, max_byte: usize) -> usize {
    let mut idx = max_byte.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, min_byte: usize) -> usize {
    let mut idx = min_byte.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}
