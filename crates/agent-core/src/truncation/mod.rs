use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const DEFAULT_RING_BUFFER_BYTES: usize = 64 * 1024;
const RING_HEAD_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TruncatedOutput {
    pub content: String,
    pub truncated: bool,
    pub total_bytes: usize,
    pub total_lines: usize,
}

#[derive(Debug)]
pub struct OutputRingBuffer {
    max_bytes: usize,
    head_cap: usize,
    tail_cap: usize,
    head: Vec<u8>,
    tail: Vec<u8>,
    total_bytes: usize,
    overflowed: bool,
    spill_path: Option<PathBuf>,
    spill_file: Option<File>,
}

impl OutputRingBuffer {
    pub fn new(max_bytes: usize) -> Self {
        let cap = max_bytes.max(1);
        let head_cap = (cap / 4).min(RING_HEAD_BYTES).max(1.min(cap));
        let tail_cap = cap.saturating_sub(head_cap);
        Self {
            max_bytes: cap,
            head_cap,
            tail_cap,
            head: Vec::with_capacity(head_cap.min(4096)),
            tail: Vec::with_capacity(tail_cap.min(4096)),
            total_bytes: 0,
            overflowed: false,
            spill_path: None,
            spill_file: None,
        }
    }

    pub fn with_spill_path(max_bytes: usize, spill_path: PathBuf) -> Self {
        let mut buf = Self::new(max_bytes);
        buf.spill_path = Some(spill_path);
        buf
    }

    pub fn push(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        self.total_bytes = self.total_bytes.saturating_add(chunk.len());

        if let Some(file) = self.spill_file.as_mut() {
            let _ = file.write_all(chunk);
        }

        let mut rest = chunk;
        if self.head.len() < self.head_cap {
            let take = rest.len().min(self.head_cap - self.head.len());
            self.head.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
        }
        if rest.is_empty() {
            return;
        }

        if self.tail_cap == 0 {
            self.mark_overflow_and_spill(chunk);
            return;
        }

        if self.tail.len() + rest.len() > self.tail_cap {
            self.mark_overflow_and_spill(rest);
            if rest.len() >= self.tail_cap {
                self.tail.clear();
                self.tail
                    .extend_from_slice(&rest[rest.len() - self.tail_cap..]);
            } else {
                let drop_count = self.tail.len() + rest.len() - self.tail_cap;
                self.tail.drain(0..drop_count);
                self.tail.extend_from_slice(rest);
            }
        } else {
            self.tail.extend_from_slice(rest);
        }
    }

    fn mark_overflow_and_spill(&mut self, newly_arrived: &[u8]) {
        if !self.overflowed {
            self.overflowed = true;
            if self.spill_file.is_none()
                && let Some(path) = self.spill_path.as_ref()
            {
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Ok(mut file) = OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(path)
                {
                    let _ = file.write_all(&self.head);
                    let _ = file.write_all(&self.tail);
                    let _ = file.write_all(newly_arrived);
                    self.spill_file = Some(file);
                }
            }
        }
    }

    pub fn in_memory_bytes(&self) -> usize {
        self.head.len().saturating_add(self.tail.len())
    }

    pub const fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub const fn overflowed(&self) -> bool {
        self.overflowed
    }

    pub fn spill_path(&self) -> Option<&Path> {
        if self.spill_file.is_some() {
            self.spill_path.as_deref()
        } else {
            None
        }
    }

    pub fn finish_bytes(mut self) -> (Vec<u8>, bool, Option<PathBuf>) {
        if let Some(mut file) = self.spill_file.take() {
            let _ = file.flush();
        }
        let spilled = if self.overflowed {
            self.spill_path.clone()
        } else {
            None
        };
        if !self.overflowed {
            let mut combined = self.head;
            combined.extend_from_slice(&self.tail);
            return (combined, false, None);
        }
        let omitted = self
            .total_bytes
            .saturating_sub(self.head.len().saturating_add(self.tail.len()));
        let marker = match spilled.as_ref() {
            Some(path) => format!(
                "\n... [omitted {omitted} bytes; full output spilled to {}] ...\n",
                path.display()
            ),
            None => format!("\n... [omitted {omitted} bytes] ...\n"),
        };
        let mut combined = Vec::with_capacity(self.head.len() + marker.len() + self.tail.len());
        combined.extend_from_slice(&self.head);
        combined.extend_from_slice(marker.as_bytes());
        combined.extend_from_slice(&self.tail);
        (combined, true, spilled)
    }
}

pub fn collapse_ansi_and_spinners(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut stripped = Vec::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        if bytes[i] == 0x1B {
            i += 1;
            if i >= len {
                break;
            }
            match bytes[i] {
                b'[' => {
                    i += 1;
                    while i < len {
                        let b = bytes[i];
                        i += 1;
                        if (0x40..=0x7E).contains(&b) {
                            break;
                        }
                    }
                }
                b']' => {
                    i += 1;
                    while i < len {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1B && i + 1 < len && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                _ => {
                    i += 1;
                }
            }
            continue;
        }
        stripped.push(bytes[i]);
        i += 1;
    }

    let decoded = String::from_utf8_lossy(&stripped);
    let normalized = decoded.replace("\r\n", "\n");
    let mut out_lines: Vec<String> = Vec::new();
    for raw_line in normalized.split('\n') {
        let segment = raw_line
            .rsplit('\r')
            .find(|part| !part.is_empty())
            .unwrap_or("");
        let clean: String = segment
            .chars()
            .filter(|&c| c == '\t' || !c.is_control())
            .collect();
        if out_lines
            .last()
            .is_some_and(|prev| prev == &clean && !clean.is_empty())
        {
            continue;
        }
        out_lines.push(clean);
    }
    out_lines.join("\n")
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

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::{DEFAULT_RING_BUFFER_BYTES, OutputRingBuffer, collapse_ansi_and_spinners};

    #[test]
    fn ansi_and_spinner_collapse_reduces_five_hundred_redraws_to_one_line() {
        let mut noisy = String::new();
        for i in 0..500 {
            let _ = write!(noisy, "\x1b[36m⠋ Working {i}%\x1b[0m\r");
        }
        noisy.push_str("\x1b[32mDone 100%\x1b[0m\nLine two\nLine two\n");
        let clean = collapse_ansi_and_spinners(&noisy);
        assert_eq!(clean, "Done 100%\nLine two\n");
    }

    #[test]
    fn output_ring_buffer_caps_ram_and_spills_overflow_to_disk() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let spill = dir.path().join("artifacts").join("tool-1.log");
        let mut ring = OutputRingBuffer::with_spill_path(DEFAULT_RING_BUFFER_BYTES, spill.clone());
        let block = vec![b'A'; 4096];
        for _ in 0..64 {
            ring.push(&block);
        }
        assert!(ring.in_memory_bytes() <= DEFAULT_RING_BUFFER_BYTES);
        assert!(ring.overflowed());
        assert_eq!(ring.total_bytes(), 64 * 4096);
        let (rendered, truncated, spilled_path) = ring.finish_bytes();
        assert!(truncated);
        assert_eq!(spilled_path.as_deref(), Some(spill.as_path()));
        assert!(rendered.len() <= DEFAULT_RING_BUFFER_BYTES + 256);
        let on_disk = std::fs::read(&spill)?;
        assert_eq!(on_disk.len(), 64 * 4096);
        Ok(())
    }
}
