//! MCP 服务目录与适配：服务注册表、目录、工具适配器。

pub mod adapter;
mod catalog;
pub mod registry;
#[path = "resources.rs"]
pub mod resources;
