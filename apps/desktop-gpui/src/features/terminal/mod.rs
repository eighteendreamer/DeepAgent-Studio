//! Native display/input seam. No PTY, process, network, lease or persistence here.
mod bytes;
mod element;
mod glyph;
mod ime;
mod input;
mod palette;
pub mod probe;
mod screen;
#[cfg(test)]
mod tests;
mod view;

pub use view::TerminalView;
