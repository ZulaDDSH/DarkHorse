use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const DEFAULT_RING_BUFFER_BYTES: usize = 64 * 1024;
/// Upper bound on bytes written to a spill file; output past it is dropped
/// from the file (the in-memory head/tail view is unaffected).
pub const DEFAULT_MAX_SPILL_BYTES: u64 = 32 * 1024 * 1024;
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
    max_spill_bytes: u64,
    spilled_bytes: u64,
    spill_capped: bool,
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
            max_spill_bytes: DEFAULT_MAX_SPILL_BYTES,
            spilled_bytes: 0,
            spill_capped: false,
        }
    }

    pub fn with_spill_path(max_bytes: usize, spill_path: PathBuf) -> Self {
        let mut buf = Self::new(max_bytes);
        buf.spill_path = Some(spill_path);
        buf
    }

    /// Overrides the spill-file size cap (default [`DEFAULT_MAX_SPILL_BYTES`]).
    pub const fn with_max_spill_bytes(mut self, max_spill_bytes: u64) -> Self {
        self.max_spill_bytes = max_spill_bytes;
        self
    }

    fn write_spill(&mut self, data: &[u8]) {
        let Some(file) = self.spill_file.as_mut() else {
            return;
        };
        let room = self.max_spill_bytes.saturating_sub(self.spilled_bytes);
        let take = usize::try_from(room).unwrap_or(usize::MAX).min(data.len());
        if take > 0 && file.write_all(&data[..take]).is_ok() {
            self.spilled_bytes = self.spilled_bytes.saturating_add(take as u64);
        }
        if take < data.len() {
            self.spill_capped = true;
            let _ = file.flush();
            self.spill_file = None;
        }
    }

    pub fn push(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        self.total_bytes = self.total_bytes.saturating_add(chunk.len());

        if self.spill_file.is_some() {
            self.write_spill(chunk);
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
                && let Some(path) = self.spill_path.clone()
                && let Some(file) = open_spill_file(&path)
            {
                self.spill_file = Some(file);
                let head = std::mem::take(&mut self.head);
                let tail = std::mem::take(&mut self.tail);
                self.write_spill(&head);
                self.write_spill(&tail);
                self.write_spill(newly_arrived);
                self.head = head;
                self.tail = tail;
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
        if self.spill_file.is_some() || self.spilled_bytes > 0 {
            self.spill_path.as_deref()
        } else {
            None
        }
    }

    pub fn finish_bytes(mut self) -> (Vec<u8>, bool, Option<PathBuf>) {
        if let Some(mut file) = self.spill_file.take() {
            let _ = file.flush();
        }
        let spilled = if self.overflowed && self.spilled_bytes > 0 {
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
            Some(path) if self.spill_capped => format!(
                "\n... [omitted {omitted} bytes; first {} bytes spilled to {}] ...\n",
                self.spilled_bytes,
                path.display()
            ),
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

/// Opens a fresh spill file, refusing to write through a symlinked spill
/// directory (or its parent) or to reuse an existing path.
fn open_spill_file(path: &Path) -> Option<File> {
    let parent = path.parent()?;
    fs::create_dir_all(parent).ok()?;
    for dir in [Some(parent), parent.parent()].into_iter().flatten() {
        if fs::symlink_metadata(dir).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return None;
        }
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .ok()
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
    fn spill_file_is_capped() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let spill = dir.path().join("artifacts").join("tool-cap.log");
        let mut ring =
            OutputRingBuffer::with_spill_path(1024, spill.clone()).with_max_spill_bytes(10 * 1024);
        let block = vec![b'B'; 4096];
        for _ in 0..16 {
            ring.push(&block);
        }
        let (rendered, truncated, spilled_path) = ring.finish_bytes();
        assert!(truncated);
        assert_eq!(spilled_path.as_deref(), Some(spill.as_path()));
        assert_eq!(std::fs::read(&spill)?.len(), 10 * 1024);
        let rendered = String::from_utf8_lossy(&rendered);
        assert!(rendered.contains("first 10240 bytes spilled"), "{rendered}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn spill_refuses_symlinked_artifacts_dir() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let ws_meta = dir.path().join(".darkhorse");
        std::fs::create_dir(&ws_meta)?;
        std::os::unix::fs::symlink(outside.path(), ws_meta.join("artifacts"))?;
        let spill = ws_meta.join("artifacts").join("tool-link.log");

        let mut ring = OutputRingBuffer::with_spill_path(1024, spill);
        ring.push(&vec![b'C'; 8192]);
        let (_rendered, truncated, spilled_path) = ring.finish_bytes();
        assert!(truncated);
        assert_eq!(spilled_path, None);
        assert_eq!(std::fs::read_dir(outside.path())?.count(), 0);
        Ok(())
    }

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
