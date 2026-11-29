//! Shared SSH connection management over the existing backend and configuration.
mod agent_manager;
mod connection;
#[cfg(test)]
mod connection_tests;
mod credential_fields;
mod credentials;
mod dialogs;
mod fields;
mod flow;
mod form;
mod importer;
mod layout;
mod options;
mod routing;
mod row_actions;
#[cfg(test)]
mod tests;
mod trust;
mod view;

mod picker;
pub use connection::ConnectionPhase;
pub use view::ConnectionManager;
