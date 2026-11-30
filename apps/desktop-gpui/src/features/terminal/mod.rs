//! Native display/input seam. No PTY, process, network, lease or persistence here.
mod bytes;
mod element;
mod glyph;
mod ime;
mod input;
pub mod layout;
pub mod live;
mod live_dialog;
#[cfg(test)]
mod live_tests;
mod palette;
mod policy;
pub mod probe;
mod screen;
#[cfg(test)]
mod tests;
mod view;

pub use view::TerminalView;
#[derive(Clone)]
pub enum TerminalEvent {
    Input(Vec<u8>),
    Reply(Vec<u8>),
    Resize(u16, u16),
    Paste(String),
}
