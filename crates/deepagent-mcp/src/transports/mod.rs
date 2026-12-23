//! MCP 传输层：stdio 本地进程与 HTTP/SSE 托管服务，Windows 作业对象管理。

#[cfg(feature = "http")]
pub mod http;
pub mod stdio;
pub mod transport;
