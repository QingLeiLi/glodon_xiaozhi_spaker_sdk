pub mod audio;
pub mod backend;
mod bluetooth;
pub mod buttons;
pub mod config;
pub mod device;
pub mod engine;
pub mod monitor;
pub mod protocol;
pub mod shell;
pub mod speaker;
pub mod transport;

pub mod base {
    pub type AppError = Box<dyn std::error::Error + Send + Sync>;
}
