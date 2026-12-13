use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::config::RpcMode;

/// A Discord application ID baked in at build time. One public application
/// registered by the distributor serves every installation: end users only
/// need Discord running and nothing to create. Override with
/// `EXCLOUD_DISCORD_CLIENT_ID=... cargo build --release`.
pub const EMBEDDED_CLIENT_ID: &str = match option_env!("EXCLOUD_DISCORD_CLIENT_ID") {
    Some(value) => value,
    None => "1581189696636326001",
};

pub struct Discord {
    tx: Sender<Update>,
}

pub enum Update {
    Show {
        client_id: String,
        title: String,
        artist: String,
        mode: RpcMode,
        website: bool,
        artwork: Option<String>,
        duration_ms: u64,
        position_ms: u64,
        playing: bool,
    },
    Clear,
}

impl Discord {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("discord-rpc".into())
            .spawn(move || run(rx))
            .ok();
        Self { tx }
    }

    pub fn send(&self, update: Update) {
        let _ = self.tx.send(update);
    }
}

fn run(rx: Receiver<Update>) {
    let pid = std::process::id();
    let mut conn: Option<(File, String)> = None;
    let mut desired: Option<Update> = None;
    let mut sent: Option<String> = None;
    let mut retry_at = std::time::Instant::now();

    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(update) => {
                desired = Some(update);
                while let Ok(latest) = rx.try_recv() {
                    desired = Some(latest);
                }
                if let Some(Update::Clear) = desired
                    && conn.is_none()
                {
                    sent = None;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        let Some(update) = desired.as_ref() else {
            continue;
        };

        if let Update::Clear = update {
            if let Some((file, _)) = conn.as_mut() {
                let _ = write_frame(file, 1, &set_activity(pid, None));
            }
            sent = None;
            desired = None;
            continue;
        }

        let Update::Show {
            client_id,
            title,
            artist,
            mode,
            website,
            artwork,
            duration_ms,
            position_ms,
            playing,
        } = update
        else {
            continue;
        };

        let key = format!(
            "{client_id}\u{1f}{title}\u{1f}{artist}\u{1f}{mode:?}\u{1f}{website}\u{1f}{position_ms}"
        );

        let needs_connect = match &conn {
            Some((_, id)) => id != client_id,
            None => true,
        };
        if needs_connect {
            conn = None;
            sent = None;
            if std::time::Instant::now() < retry_at {
                continue;
            }
            match connect() {
                Some(mut file) => {
                    let handshake = json!({ "v": 1, "client_id": client_id });
                    if write_frame(&mut file, 0, &handshake).is_err() {
                        retry_at = std::time::Instant::now() + Duration::from_secs(5);
                        continue;
                    }
                    conn = Some((file, client_id.clone()));
                }
                None => {
                    retry_at = std::time::Instant::now() + Duration::from_secs(10);
                    continue;
                }
            }
        }

        if sent.as_deref() == Some(key.as_str()) {
            continue;
        }

        let now = now_ms();
        let start = now.saturating_sub(*position_ms) as i64;
        let end = start + *duration_ms as i64;
        // The compact line next to the username (the activity title). The
        // listener picks how the track is summarised there.
        let status = match mode {
            RpcMode::Artist => format!("{artist} - ex/cloud"),
            RpcMode::Track => format!("{title} - ex/cloud"),
            RpcMode::Both => format!("{title} - {artist}"),
        };
        let mut activity = json!({
            "type": 2,
            "name": status,
            "details": title,
            "state": artist,
            "instance": true,
        });
        if *website {
            const LINK: &str = "https://github.com/mayripia/excloud";
            // A real button under the listening lines of the profile card.
            // Discord keeps the track/artist lines plain and renders up to two
            // custom buttons beneath them.
            activity["buttons"] = json!([
                { "label": "Website", "url": LINK }
            ]);
        }
        if *playing {
            activity["timestamps"] = json!({ "start": start, "end": end });
        }
        if let Some(art) = artwork {
            // Discord accepts an external https URL for large_image.
            activity["assets"] = json!({ "large_image": art });
        }

        let Some((file, _)) = conn.as_mut() else {
            continue;
        };
        if write_frame(file, 1, &set_activity(pid, Some(activity))).is_err() {
            conn = None;
            sent = None;
            retry_at = std::time::Instant::now() + Duration::from_secs(5);
            continue;
        }
        sent = Some(key);
    }
}

fn set_activity(pid: u32, activity: Option<Value>) -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": pid, "activity": activity },
        "nonce": format!("{}", now_ms()),
    })
}

fn connect() -> Option<File> {
    for i in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{i}");
        if let Ok(file) = OpenOptions::new().read(true).write(true).open(path) {
            return Some(file);
        }
    }
    None
}

fn write_frame(file: &mut File, op: u32, payload: &Value) -> std::io::Result<()> {
    let bytes = payload.to_string().into_bytes();
    let mut buf = Vec::with_capacity(8 + bytes.len());
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(&bytes);
    file.write_all(&buf)?;
    file.flush()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
