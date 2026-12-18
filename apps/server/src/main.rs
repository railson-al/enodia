use std::{
    io::{IsTerminal, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream},
    path::Path,
    process::ExitCode,
    time::Duration,
};

use enodia_core::{Error, Result};
use enodia_server::{App, Config, ServerStore, serve};
use tracing_subscriber::EnvFilter;

const HELP: &str = "enodia-server [COMMAND]

  serve            Start the server (default)
  setup-token      Print the one-use token that registers a device
  devices          List registered devices
  revoke ID        Revoke a device
  backup FILE      Copy the database while the server runs
  healthcheck      Exit with an error unless the server is ready

Settings come from ENODIA_* environment variables. See docs/self-hosting.md.";

fn config() -> Result<Config> {
    Config::from_env(|name| std::env::var(name).ok())
}

fn print(text: &str) {
    // A closed pipe is not worth a panic.
    let _ = writeln!(std::io::stdout(), "{text}");
}

#[tokio::main]
async fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match arguments.as_slice() {
        [] | ["serve"] => run().await,
        ["setup-token"] => setup_token().await,
        ["devices"] => devices().await,
        ["revoke", id] => revoke(id).await,
        ["backup", file] => backup(file).await,
        ["healthcheck"] => healthcheck(),
        ["help" | "--help" | "-h"] => {
            print(HELP);
            Ok(())
        }
        _ => Err(Error::invalid(HELP)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<()> {
    tracing_subscriber::fmt()
        .with_ansi(std::io::stdout().is_terminal())
        .with_env_filter(
            EnvFilter::try_from_env("ENODIA_LOG").unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let config = config()?;
    let address = config.listen;
    let (relay, managed) = (config.relay, config.managed_sessions);
    let app = App::new(config).await?;
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|_| Error::internal(format!("Could not listen on {address}.")))?;
    tracing::info!(%address, relay, managed, "server started");
    if app.store.setup_token().is_some() {
        tracing::info!("run `enodia-server setup-token` to register the first device");
    }
    serve(app, listener, shutdown()).await?;
    tracing::info!("server stopped");
    Ok(())
}

async fn shutdown() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                () = interrupt => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    interrupt.await;
}

async fn store() -> Result<ServerStore> {
    ServerStore::open(&config()?.data).await
}

async fn setup_token() -> Result<()> {
    let store = store().await?;
    let token = match store.setup_token() {
        Some(token) => token,
        None => store.create_setup_token()?,
    };
    print(&token);
    Ok(())
}

async fn devices() -> Result<()> {
    // Who registered and who revoked a device: a device nobody paired, or
    // registered by a revoked one, deserves a look.
    let name = |id: Option<uuid::Uuid>| id.map_or_else(|| "-".to_owned(), |id| id.to_string());
    for device in store().await?.device_records().await? {
        let state = if device.revoked { "revoked" } else { "active" };
        print(&format!(
            "{}  {state}  added-by {}  revoked-by {}",
            device.id,
            name(device.added_by),
            name(device.revoked_by)
        ));
    }
    Ok(())
}

async fn revoke(id: &str) -> Result<()> {
    let id = id
        .parse()
        .map_err(|_| Error::invalid("This is not a device id."))?;
    store().await?.revoke(id, None).await
}

async fn backup(file: &str) -> Result<()> {
    store().await?.backup(Path::new(file)).await
}

fn healthcheck() -> Result<()> {
    let failed = || Error::internal("The server is not ready.");
    let mut address = config()?.listen;
    if address.ip().is_unspecified() {
        address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), address.port());
    }
    let mut stream =
        TcpStream::connect_timeout(&address, Duration::from_secs(3)).map_err(|_| failed())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|_| failed())?;
    stream
        .write_all(b"GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .map_err(|_| failed())?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).map_err(|_| failed())?;
    if answer.starts_with("HTTP/1.1 200") {
        Ok(())
    } else {
        Err(failed())
    }
}
