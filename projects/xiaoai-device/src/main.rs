use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::{net::SocketAddr, path::PathBuf, sync::Arc};
use xiaoai_device::{
    backend::{Backend, MockBackend, NativeBackend},
    config::Config,
    engine::Engine,
    protocol::Status,
    transport,
};

#[derive(Parser)]
#[command(version, about = "小爱音箱设备控制服务与本地客户端")]
struct Cli {
    #[arg(long, global = true, default_value = "/tmp/xiaoai/device/control.sock")]
    socket: PathBuf,
    #[command(subcommand)]
    command: Commands,
}
#[derive(Subcommand)]
enum Commands {
    Serve {
        #[arg(long)]
        listen: Option<SocketAddr>,
        #[arg(long, env = "XIAOAI_DEVICE_TOKEN")]
        token: Option<String>,
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        mock: bool,
    },
    /// 发送完整单条/批量 JSON；省略 --json 时从 stdin 读取。
    Call {
        #[arg(long)]
        json: Option<String>,
    },
    Info,
    Capabilities,
    Doctor,
    Speak {
        text: String,
        #[arg(long)]
        accepted: bool,
    },
    Volume {
        value: Option<u8>,
    },
    Playback {
        #[arg(value_parser=["pause","resume","stop"])]
        action: String,
    },
    Led {
        #[arg(value_parser=["show","hide"])]
        action: String,
        effect_id: u8,
    },
    Events,
    /// 输出默认设备命令配置，不访问硬件。
    PrintConfig,
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let (capability, action, params, wait) = match cli.command {
        Commands::Serve {
            listen,
            token,
            config,
            mock,
        } => {
            let mut config: Config = match config {
                Some(path) => serde_json::from_slice(&std::fs::read(path)?)?,
                None => Config::default(),
            };
            let (listen, token) = http_options(&mut config, listen, token);
            if config.adapt_legacy_playback_commands() {
                tracing::info!(
                    "adapted legacy playback templates to avoid resuming unrelated native content"
                );
            }
            if let Some(buttons) = &config.buttons {
                buttons.validate()?;
            }
            let buttons = if mock { None } else { config.buttons.clone() };
            let backend: Arc<dyn Backend> = if mock {
                Arc::new(MockBackend::default())
            } else {
                Arc::new(NativeBackend::new(config))
            };
            let engine = Engine::new(backend);
            let input = buttons
                .map(|config| tokio::spawn(xiaoai_device::buttons::run(config, engine.clone())));
            let result = transport::serve(engine, listen, cli.socket, token).await;
            if let Some(input) = input {
                input.abort();
                let _ = input.await;
            }
            return result;
        }
        Commands::PrintConfig => {
            println!("{}", serde_json::to_string_pretty(&Config::default())?);
            return Ok(());
        }
        Commands::Call { json } => {
            let input = match json {
                Some(s) => s,
                None => {
                    use std::io::Read;
                    let mut s = String::new();
                    std::io::stdin().take(262145).read_to_string(&mut s)?;
                    anyhow::ensure!(s.len() <= 262144, "request exceeds 256 KiB");
                    s
                }
            };
            let reply =
                transport::local_call(&cli.socket, serde_json::from_str::<Value>(&input)?).await?;
            return print_reply(reply);
        }
        Commands::Events => return transport::local_events(&cli.socket).await,
        Commands::Info => ("device", "info", json!({}), "completed"),
        Commands::Capabilities => ("device", "capabilities", json!({}), "completed"),
        Commands::Doctor => ("device", "diagnose", json!({}), "completed"),
        Commands::Speak { text, accepted } => (
            "speech",
            "speak",
            json!({"text":text}),
            if accepted { "accepted" } else { "completed" },
        ),
        Commands::Volume { value } => match value {
            Some(v) => ("volume", "set", json!({"value":v}), "completed"),
            None => ("volume", "get", json!({}), "completed"),
        },
        Commands::Playback { action } => {
            let reply = transport::local_call(
                &cli.socket,
                json!({"capability":"playback","action":action}),
            )
            .await?;
            return print_reply(reply);
        }
        Commands::Led { action, effect_id } => {
            let reply = transport::local_call(
                &cli.socket,
                json!({"capability":"led","action":action,"params":{"effect_id":effect_id}}),
            )
            .await?;
            return print_reply(reply);
        }
    };
    print_reply(
        transport::local_call(
            &cli.socket,
            json!({"capability":capability,"action":action,"params":params,"wait":wait}),
        )
        .await?,
    )
}
fn print_reply(reply: xiaoai_device::protocol::Reply) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(&reply)?);
    if matches!(reply.status, Status::Failed | Status::PartialFailed) {
        std::process::exit(1);
    }
    Ok(())
}

fn http_options(
    config: &mut Config,
    listen: Option<SocketAddr>,
    token: Option<String>,
) -> (SocketAddr, Option<String>) {
    let configured_token = config.http.token.take();
    (
        listen
            .or(config.http.listen)
            .unwrap_or_else(|| "127.0.0.1:8090".parse().unwrap()),
        token.or(configured_token),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn http_config_credentials_load_without_token_files_and_cli_can_override() {
        let raw = r#"{"http":{"listen":"0.0.0.0:8190","token":"fixed-device-token-123"}}"#;
        let mut config: Config = serde_json::from_str(raw).unwrap();
        let (listen, token) = http_options(&mut config, None, None);
        assert_eq!(listen.to_string(), "0.0.0.0:8190");
        assert_eq!(token.as_deref(), Some("fixed-device-token-123"));
        assert!(config.http.token.is_none());
        let mut config: Config = serde_json::from_str(raw).unwrap();
        let (listen, token) = http_options(
            &mut config,
            Some("127.0.0.1:8290".parse().unwrap()),
            Some("override-token-123".into()),
        );
        assert_eq!(listen.to_string(), "127.0.0.1:8290");
        assert_eq!(token.as_deref(), Some("override-token-123"));
        assert!(config.http.token.is_none());
    }
}
