//! Minimal ratatui/crossterm TUI consuming core `Op` events.

use harness_rs_core::events::op_event_channel;
use harness_rs_tui::run_terminal;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let (_sender, stream) = op_event_channel();
    run_terminal(stream).await
}
