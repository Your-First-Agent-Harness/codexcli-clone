//! Minimal ratatui frontend for the core operation stream.

use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use harness_rs_core::{events::OpEventStream, Op};
use ratatui::{
    backend::{Backend, CrosstermBackend, TestBackend},
    layout::{Constraint, Direction, Layout},
    widgets::{Block, Borders, Paragraph},
    Frame, Terminal,
};
use std::{io, time::Duration};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct App {
    pub lines: Vec<String>,
    pub finished: bool,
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
    let body = app.lines.join("\n");
    frame.render_widget(
        Paragraph::new(body).block(Block::default().borders(Borders::ALL).title("harness-rs")),
        chunks[0],
    );
    frame.render_widget(Paragraph::new("q: quit"), chunks[1]);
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
            && matches!(event::read()?, Event::Key(key) if key.code == KeyCode::Char('q'))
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
