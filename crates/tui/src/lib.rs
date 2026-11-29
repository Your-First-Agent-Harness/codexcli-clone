//! Minimal ratatui frontend for the core operation stream.

use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use harness_rs_core::{
    apply_patch::{FilePatch, HunkLine, Patch},
    approval::{ApprovalDecision, ApprovalRequest},
    events::OpEventStream,
    Op,
};
use ratatui::{
    backend::{Backend, CrosstermBackend, TestBackend},
    layout::{Constraint, Direction, Layout},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame, Terminal,
};
use std::{io, time::Duration};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct App {
    pub lines: Vec<String>,
    pub finished: bool,
    pub approval: ApprovalPanel,
    pub diff: Option<Patch>,
}

/// The deterministic state machine behind the y/n approval prompt.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ApprovalPanel {
    pub request: Option<ApprovalRequest>,
    pub decision: Option<ApprovalDecision>,
}

impl ApprovalPanel {
    pub fn new(request: ApprovalRequest) -> Self {
        Self {
            request: Some(request),
            decision: None,
        }
    }

    pub fn handle_key(&mut self, key: KeyCode) -> Option<ApprovalDecision> {
        let decision = match key {
            KeyCode::Char('y') | KeyCode::Char('Y') => ApprovalDecision::Allow,
            KeyCode::Char('n') | KeyCode::Char('N') => ApprovalDecision::Ask,
            _ => return None,
        };
        self.decision = Some(decision);
        Some(decision)
    }

    pub fn is_pending(&self) -> bool {
        self.request.is_some() && self.decision.is_none()
    }
}

/// Convert a parsed patch into stable, styled diff lines for the TUI.
pub fn diff_lines(patch: &Patch) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for file in &patch.files {
        let (path, prefix) = match file {
            FilePatch::Add { path, .. } => (path, "+ "),
            FilePatch::Update { path, .. } => (path, ""),
            FilePatch::Delete { path } => (path, "- "),
        };
        lines.push(Line::from(Span::styled(
            format!("{}{}", prefix, path),
            Style::default().fg(Color::Cyan),
        )));
        match file {
            FilePatch::Add { lines: added, .. } => lines.extend(added.iter().map(|line| {
                Line::from(Span::styled(
                    format!("+{line}"),
                    Style::default().fg(Color::Green),
                ))
            })),
            FilePatch::Update { hunks, .. } => {
                for hunk in hunks {
                    if let Some(header) = &hunk.header {
                        lines.push(Line::from(Span::styled(
                            header.clone(),
                            Style::default().fg(Color::Yellow),
                        )));
                    }
                    for line in &hunk.lines {
                        let (marker, color, text) = match line {
                            HunkLine::Context(text) => (' ', Color::Reset, text),
                            HunkLine::Remove(text) => ('-', Color::Red, text),
                            HunkLine::Add(text) => ('+', Color::Green, text),
                        };
                        lines.push(Line::from(Span::styled(
                            format!("{marker}{text}"),
                            Style::default().fg(color),
                        )));
                    }
                }
            }
            FilePatch::Delete { .. } => {}
        }
    }
    lines
}

impl App {
    pub fn apply(&mut self, op: Op) {
        match op {
            Op::UserInput(text) => self.lines.push(format!("> {text}")),
            Op::AssistantDelta(text) => {
                if let Some(line) = self.lines.last_mut() {
                    if line.starts_with("assistant: ") {
                        line.push_str(&text);
                        return;
                    }
                }
                self.lines.push(format!("assistant: {text}"));
            }
            Op::ToolStarted { name } => self.lines.push(format!("tool {name} started")),
            Op::ToolFinished { name, output } => {
                self.lines.push(format!("tool {name}: {output}"));
            }
            Op::TurnFinished => self.finished = true,
        }
    }
}

pub fn draw(frame: &mut Frame<'_>, app: &App) {
    let area = frame.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(area);
    let mut body_lines = app
        .lines
        .iter()
        .cloned()
        .map(Line::from)
        .collect::<Vec<_>>();
    if let Some(patch) = &app.diff {
        body_lines.extend(diff_lines(patch));
    }
    frame.render_widget(
        Paragraph::new(body_lines)
            .block(Block::default().borders(Borders::ALL).title("harness-rs")),
        chunks[0],
    );
    if app.approval.is_pending() {
        let request = app
            .approval
            .request
            .as_ref()
            .expect("pending approval has request");
        let command = request.argv.join(" ");
        let prompt = Paragraph::new(format!("Allow {} {}? [y]es/[n]o", request.tool, command))
            .block(Block::default().borders(Borders::ALL).title("approval"));
        let popup = centered_rect(70, 5, area);
        frame.render_widget(ratatui::widgets::Clear, popup);
        frame.render_widget(prompt, popup);
    }
    frame.render_widget(Paragraph::new("q: quit  y/n: approval"), chunks[1]);
}

fn centered_rect(
    width_percent: u16,
    height: u16,
    area: ratatui::layout::Rect,
) -> ratatui::layout::Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length((area.height.saturating_sub(height)) / 2),
            Constraint::Length(height),
            Constraint::Min(0),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - width_percent) / 2),
            Constraint::Percentage(width_percent),
            Constraint::Min(0),
        ])
        .split(vertical[1])[1]
}

pub fn render<B: Backend>(terminal: &mut Terminal<B>, app: &App) -> io::Result<()> {
    terminal.draw(|frame| draw(frame, app)).map(|_| ())
}

async fn run_loop<B: Backend>(
    terminal: &mut Terminal<B>,
    mut stream: OpEventStream,
    read_input: bool,
) -> io::Result<()> {
    let mut app = App::default();
    render(terminal, &app)?;
    loop {
        if read_input
            && event::poll(Duration::from_millis(10))?
            && if let Event::Key(key) = event::read()? {
                if key.code == KeyCode::Char('q') {
                    true
                } else {
                    app.approval.handle_key(key.code);
                    false
                }
            } else {
                false
            }
        {
            break;
        }
        match tokio::time::timeout(Duration::from_millis(50), stream.next()).await {
            Ok(Some(op)) => {
                app.apply(op);
                render(terminal, &app)?;
            }
            Ok(None) => break,
            Err(_) => continue,
        }
    }
    Ok(())
}

/// Consume operations without touching the process input device (safe for tests).
pub async fn run<B: Backend>(terminal: &mut Terminal<B>, stream: OpEventStream) -> io::Result<()> {
    run_loop(terminal, stream, false).await
}

pub async fn run_terminal(stream: OpEventStream) -> io::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    if let Err(error) = execute!(stdout, EnterAlternateScreen) {
        let _ = disable_raw_mode();
        return Err(error);
    }
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let result = run_loop(&mut terminal, stream, true).await;
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

/// A deterministic rendering helper used by tests and embedding callers.
pub fn render_test(app: &App, width: u16, height: u16) -> io::Result<String> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    render(&mut terminal, app)?;
    let buffer = terminal.backend().buffer();
    Ok((0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer.cell((x, y)).map(|cell| cell.symbol()).unwrap_or(" "))
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_rs_core::events::op_event_channel;

    #[test]
    fn approval_panel_is_deterministic_and_renders_on_test_backend() {
        let request = ApprovalRequest {
            tool: "shell".into(),
            argv: vec!["printf".into(), "ok".into()],
            requested: true,
            failed: false,
        };
        let mut panel = ApprovalPanel::new(request);
        assert!(panel.is_pending());
        assert_eq!(
            panel.handle_key(KeyCode::Char('y')),
            Some(ApprovalDecision::Allow)
        );
        assert!(!panel.is_pending());
        let app = App {
            approval: ApprovalPanel::new(ApprovalRequest {
                tool: "shell".into(),
                argv: vec!["echo".into(), "ok".into()],
                requested: true,
                failed: false,
            }),
            ..App::default()
        };
        let output = render_test(&app, 50, 8).expect("test backend render");
        assert!(output.contains("approval"));
        assert!(output.contains("[y]es/[n]o"));
    }

    #[test]
    fn diff_lines_use_stable_markers_and_file_headers() {
        let patch = Patch {
            files: vec![FilePatch::Update {
                path: "src/lib.rs".into(),
                hunks: vec![harness_rs_core::apply_patch::Hunk {
                    header: Some("@@ -1 +1 @@".into()),
                    lines: vec![HunkLine::Remove("old".into()), HunkLine::Add("new".into())],
                }],
            }],
        };
        let rendered = diff_lines(&patch)
            .into_iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("src/lib.rs"));
        assert!(rendered.contains("-old"));
        assert!(rendered.contains("+new"));
    }

    #[test]
    fn deterministic_test_backend_renders_ops_without_panic() {
        let mut app = App::default();
        app.apply(Op::UserInput("hello".into()));
        app.apply(Op::AssistantDelta("world".into()));
        app.apply(Op::TurnFinished);
        let output = render_test(&app, 40, 8).expect("test backend render");
        assert!(output.contains("> hello"));
        assert!(output.contains("assistant: world"));
        assert!(app.finished);
    }

    #[tokio::test]
    async fn event_loop_consumes_ordered_ops() {
        let (sender, stream) = op_event_channel();
        sender.send(Op::UserInput("one".into()));
        sender.send(Op::TurnFinished);
        drop(sender);
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).expect("backend");
        run(&mut terminal, stream).await.expect("event loop");
        assert!(terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .any(|cell| cell.symbol() == "o"));
    }
}
