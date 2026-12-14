//! Local terminals over a native PTY (ConPTY on Windows).

use std::{
    io::{Read, Write},
    time::Duration,
};

use bytes::Bytes;
use enodia_core::{
    Error, ErrorCode, Result,
    ports::{TRANSPORT_QUEUE, TerminalTransport, TransportEvent, TransportInput},
};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use tokio::sync::{mpsc, oneshot};

const READ_BUFFER: usize = 32 * 1024;
/// Output still in flight after the shell exits is drained for this long.
const DRAIN: Duration = Duration::from_millis(300);

const fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Starts `shell`, or the user's default shell. Must run inside Tokio.
pub fn open(shell: Option<&str>, cols: u16, rows: u16) -> Result<TerminalTransport> {
    let failed = || Error::internal("Could not open a local terminal.");
    let pair = native_pty_system()
        .openpty(size(cols, rows))
        .map_err(|_| failed())?;
    let mut command = match shell.map(str::trim).filter(|s| !s.is_empty()) {
        Some(shell) => CommandBuilder::new(shell),
        None => CommandBuilder::new_default_prog(),
    };
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command.env("TERM_PROGRAM", "Enodia");
    if let Some(home) = std::env::home_dir() {
        command.cwd(home);
    }
    let mut child = pair.slave.spawn_command(command).map_err(|_| {
        Error::new(
            ErrorCode::NotFound,
            "The shell could not be started. Check it in Settings.",
        )
    })?;
    drop(pair.slave);
    let mut killer = child.clone_killer();
    let mut reader = pair.master.try_clone_reader().map_err(|_| failed())?;
    let mut writer = pair.master.take_writer().map_err(|_| failed())?;
    let master = pair.master;

    let (input, mut commands) = mpsc::channel::<TransportInput>(TRANSPORT_QUEUE);
    let (events, output) = mpsc::channel(TRANSPORT_QUEUE);
    let (chunks, mut from_reader) = mpsc::channel::<Bytes>(TRANSPORT_QUEUE);
    let (exited, exit) = oneshot::channel();

    // PTY I/O blocks, so each direction gets its own thread.
    std::thread::spawn(move || {
        let mut buffer = vec![0; READ_BUFFER];
        while let Ok(read @ 1..) = reader.read(&mut buffer) {
            let chunk = Bytes::copy_from_slice(&buffer[..read]);
            if chunks.blocking_send(chunk).is_err() {
                break;
            }
        }
    });
    std::thread::spawn(move || {
        while let Some(command) = commands.blocking_recv() {
            match command {
                TransportInput::Data(data) => {
                    if writer
                        .write_all(&data)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
                TransportInput::Resize { cols, rows } => {
                    let _ = master.resize(size(cols, rows));
                }
                TransportInput::Close => break,
            }
        }
        // Reached on close and when the handle is dropped.
        let _ = killer.kill();
    });
    std::thread::spawn(move || {
        let _ = exited.send(child.wait().ok().map(|status| status.exit_code()));
    });

    tokio::spawn(async move {
        let mut exit = exit;
        let exit_code = loop {
            tokio::select! {
                biased;
                Some(chunk) = from_reader.recv() => {
                    if events.send(TransportEvent::Data(chunk)).await.is_err() {
                        return;
                    }
                }
                code = &mut exit => break code.ok().flatten(),
            }
        };
        // Background jobs may keep the PTY open, so end of file cannot be
        // awaited without a limit.
        while let Ok(Some(chunk)) = tokio::time::timeout(DRAIN, from_reader.recv()).await {
            if events.send(TransportEvent::Data(chunk)).await.is_err() {
                return;
            }
        }
        let _ = events
            .send(TransportEvent::Closed {
                exit_code,
                error: None,
            })
            .await;
    });
    Ok(TerminalTransport { input, output })
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;

    async fn read_until(transport: &mut TerminalTransport, needle: &str) -> String {
        let mut text = String::new();
        while !text.contains(needle) {
            let event = tokio::time::timeout(Duration::from_secs(10), transport.output.recv());
            match event.await.expect("timed out").expect("closed") {
                TransportEvent::Data(data) => text.push_str(&String::from_utf8_lossy(&data)),
                TransportEvent::Closed { .. } => panic!("closed early: {text}"),
            }
        }
        text
    }

    async fn send(transport: &TerminalTransport, text: &'static str) {
        transport
            .input
            .send(TransportInput::Data(text.into()))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn shell_resize_interrupt_and_exit_code() {
        let mut t = open(Some("/bin/sh"), 80, 24).unwrap();
        send(&t, "stty size\n").await;
        read_until(&mut t, "24 80").await;
        t.input
            .send(TransportInput::Resize {
                cols: 100,
                rows: 30,
            })
            .await
            .unwrap();
        send(&t, "stty size; echo 'olá 漢'\n").await;
        let text = read_until(&mut t, "漢\r\n").await;
        assert!(text.contains("30 100"), "{text}");
        send(&t, "sleep 60\n").await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        send(&t, "\x03").await;
        send(&t, "echo back$((40+2))\n").await;
        read_until(&mut t, "back42").await;
        send(&t, "exit 7\n").await;
        loop {
            if let TransportEvent::Closed { exit_code, error } = t.output.recv().await.unwrap() {
                assert_eq!(exit_code, Some(7));
                assert!(error.is_none());
                break;
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn dropping_the_handle_kills_the_shell() {
        let mut t = open(Some("/bin/sh"), 80, 24).unwrap();
        send(&t, "echo pid=$$; echo do''ne\n").await;
        let text = read_until(&mut t, "done\r\n").await;
        let pid = text
            .rsplit("pid=")
            .next()
            .unwrap()
            .split('\r')
            .next()
            .unwrap()
            .to_owned();
        assert!(pid.parse::<u32>().is_ok(), "{text}");
        drop(t);
        for _ in 0..50 {
            if !std::path::Path::new(&format!("/proc/{pid}")).exists() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("shell survived");
    }

    #[tokio::test]
    async fn missing_shell_is_a_clear_error() {
        let error = open(Some("/nonexistent/shell"), 80, 24).err().unwrap();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
}
