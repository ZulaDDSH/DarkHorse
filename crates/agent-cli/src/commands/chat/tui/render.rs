use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use super::state::ChatState;
use super::transcript::{Row, Tone, rows};

/// Draws the whole screen: transcript, input box, status bar and the approval popup.
pub(crate) fn draw(frame: &mut Frame<'_>, state: &ChatState) {
    let area = frame.area();
    let [transcript, input, status] = Layout::vertical([
        Constraint::Min(3),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .areas(area);
    draw_transcript(frame, state, transcript);
    draw_input(frame, state, input);
    draw_status(frame, state, status);
    if let Some(request) = state.approval() {
        draw_approval(frame, &request.summary, area);
    }
}

fn draw_transcript(frame: &mut Frame<'_>, state: &ChatState, area: Rect) {
    let block = Block::bordered().title(" chat ");
    let inner = block.inner(area);
    let all = rows(state.entries(), usize::from(inner.width));
    let height = usize::from(inner.height);
    let bottom = all.len().saturating_sub(height);
    let top = bottom.saturating_sub(state.scroll_back());
    let lines: Vec<Line<'_>> = all.iter().skip(top).take(height).map(row_line).collect();
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn row_line(row: &Row) -> Line<'_> {
    Line::from(vec![
        Span::styled(row.label, label_style(row.tone)),
        Span::styled(row.text.as_str(), body_style(row.tone)),
    ])
}

fn draw_input(frame: &mut Frame<'_>, state: &ChatState, area: Rect) {
    let block = Block::bordered().title(" message ");
    let inner = block.inner(area);
    let (text, column) = state.input().visible(usize::from(inner.width));
    frame.render_widget(Paragraph::new(text).block(block), area);
    if state.approval().is_none() {
        let offset = u16::try_from(column).unwrap_or(0);
        frame.set_cursor_position((inner.x.saturating_add(offset), inner.y));
    }
}

fn draw_status(frame: &mut Frame<'_>, state: &ChatState, area: Rect) {
    let text = format!(
        " {} | thread {} | model {} | PgUp/PgDn scroll | Ctrl+L latest | Ctrl+C quit ",
        state.status_text(),
        state.thread_id(),
        state.model()
    );
    let style = Style::default().fg(Color::White).bg(Color::DarkGray);
    frame.render_widget(Paragraph::new(text).style(style), area);
}

fn draw_approval(frame: &mut Frame<'_>, summary: &str, area: Rect) {
    let popup = centered(area, 72, 7);
    let block = Block::bordered()
        .title(" approval needed ")
        .border_style(Style::default().fg(Color::Yellow));
    let lines = vec![
        Line::from(summary.to_owned()),
        Line::from(""),
        Line::from("[a] approve once   [s] approve for session   [d] deny"),
    ];
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }).block(block),
        popup,
    );
}

/// A `width` by `height` rectangle in the middle of `area`, never larger than `area`.
fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    let x = area.x + (area.width - width) / 2;
    let y = area.y + (area.height - height) / 2;
    Rect::new(x, y, width, height)
}

fn label_style(tone: Tone) -> Style {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    match tone {
        Tone::User => bold.fg(Color::Cyan),
        Tone::Assistant => bold.fg(Color::Green),
        Tone::Activity => Style::default().fg(Color::DarkGray),
        Tone::Notice => bold.fg(Color::Yellow),
        Tone::Error => bold.fg(Color::Red),
    }
}

fn body_style(tone: Tone) -> Style {
    match tone {
        Tone::Activity | Tone::Notice => Style::default().fg(Color::DarkGray),
        Tone::Error => Style::default().fg(Color::Red),
        Tone::User | Tone::Assistant => Style::default(),
    }
}
