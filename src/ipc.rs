use crate::config::AppConfig;
use crate::engine::{EngineCommand, SharedState};
use crate::win_util;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IpcCommand {
    UpdateConfig(AppConfig),
    SetPaused(bool),
    SuspendHotkeys(bool),
    SetSlotPlainText { slot_id: String, text: String },
    ClearSlot(String),
    ClearAllSlots,
    ResetDefaults,
    RefreshAutostart,
    ClearLogs,
    SetPortableMode(bool),
    ShutdownDaemon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum IpcRequest {
    GetState { token: String },
    Command { token: String, cmd: IpcCommand },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum IpcResponse {
    State { state: Box<SharedState> },
    Ok,
    Err { message: String },
}

pub struct IpcServer {
    pub port: u16,
    pub token: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl IpcServer {
    pub fn start(
        control_hwnd: isize,
        shared: Arc<Mutex<SharedState>>,
        engine_tx: Sender<EngineCommand>,
        daemon_shutdown: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Gagal membuka loopback IPC: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Gagal membaca port IPC: {e}"))?
            .port();
        let _ = listener.set_nonblocking(true);

        let token = generate_session_token(port);
        let token_bg = token.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);

        let handle = thread::Builder::new()
            .name("kosha-ipc".to_string())
            .spawn(move || {
                while !stop_bg.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            let _ = handle_client(
                                stream,
                                &token_bg,
                                control_hwnd,
                                &shared,
                                &engine_tx,
                                &daemon_shutdown,
                            );
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(40));
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("Gagal memulai thread IPC: {e}"))?;

        Ok(Self {
            port,
            token,
            stop,
            handle: Some(handle),
        })
    }

    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn handle_client(
    stream: TcpStream,
    expected_token: &str,
    control_hwnd: isize,
    shared: &Arc<Mutex<SharedState>>,
    engine_tx: &Sender<EngineCommand>,
    daemon_shutdown: &Arc<AtomicBool>,
) -> Result<(), String> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let mut writer = stream
        .try_clone()
        .map_err(|e| format!("IPC clone error: {e}"))?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("IPC read error: {e}"))?;

    let req: IpcRequest = match serde_json::from_str(line.trim()) {
        Ok(r) => r,
        Err(e) => {
            write_response(
                &mut writer,
                &IpcResponse::Err {
                    message: format!("Invalid request: {e}"),
                },
            )?;
            return Ok(());
        }
    };

    let resp = match req {
        IpcRequest::GetState { token } => {
            if token != expected_token {
                IpcResponse::Err {
                    message: "Unauthorized IPC token".to_string(),
                }
            } else {
                let st = shared.lock().unwrap().clone();
                IpcResponse::State {
                    state: Box::new(st),
                }
            }
        }
        IpcRequest::Command { token, cmd } => {
            if token != expected_token {
                IpcResponse::Err {
                    message: "Unauthorized IPC token".to_string(),
                }
            } else {
                match cmd {
                    IpcCommand::UpdateConfig(cfg) => {
                        let _ = engine_tx.send(EngineCommand::UpdateConfig(cfg));
                    }
                    IpcCommand::SetPaused(p) => {
                        let _ = engine_tx.send(EngineCommand::SetPaused(p));
                    }
                    IpcCommand::SuspendHotkeys(s) => {
                        let _ = engine_tx.send(EngineCommand::SuspendHotkeys(s));
                    }
                    IpcCommand::SetSlotPlainText { slot_id, text } => {
                        let _ = engine_tx.send(EngineCommand::SetSlotPlainText { slot_id, text });
                    }
                    IpcCommand::ClearSlot(id) => {
                        let _ = engine_tx.send(EngineCommand::ClearSlot(id));
                    }
                    IpcCommand::ClearAllSlots => {
                        let _ = engine_tx.send(EngineCommand::ClearAllSlots);
                    }
                    IpcCommand::ResetDefaults => {
                        let _ = engine_tx.send(EngineCommand::ResetDefaults);
                    }
                    IpcCommand::RefreshAutostart => {
                        let _ = engine_tx.send(EngineCommand::RefreshAutostart);
                    }
                    IpcCommand::ClearLogs => {
                        let _ = engine_tx.send(EngineCommand::ClearLogs);
                    }
                    IpcCommand::SetPortableMode(enable) => {
                        let _ = engine_tx.send(EngineCommand::SetPortableMode(enable));
                    }
                    IpcCommand::ShutdownDaemon => {
                        daemon_shutdown.store(true, Ordering::SeqCst);
                    }
                }
                win_util::notify_daemon_ipc_cmd(control_hwnd);
                IpcResponse::Ok
            }
        }
    };

    write_response(&mut writer, &resp)?;
    Ok(())
}

fn write_response(stream: &mut TcpStream, resp: &IpcResponse) -> Result<(), String> {
    let mut payload =
        serde_json::to_string(resp).map_err(|e| format!("IPC encode error: {e}"))?;
    payload.push('\n');
    stream
        .write_all(payload.as_bytes())
        .map_err(|e| format!("IPC write error: {e}"))?;
    let _ = stream.flush();
    Ok(())
}

#[derive(Clone)]
pub struct IpcClient {
    port: u16,
    token: String,
}

impl IpcClient {
    pub fn new(port: u16, token: String) -> Self {
        Self { port, token }
    }

    pub fn fetch_state(&self) -> Result<SharedState, String> {
        let req = IpcRequest::GetState {
            token: self.token.clone(),
        };
        match self.send_request(&req)? {
            IpcResponse::State { state } => Ok(*state),
            IpcResponse::Err { message } => Err(message),
            IpcResponse::Ok => Err("Unexpected OK response for GetState".to_string()),
        }
    }

    pub fn send_command(&self, cmd: IpcCommand) -> Result<(), String> {
        let req = IpcRequest::Command {
            token: self.token.clone(),
            cmd,
        };
        match self.send_request(&req)? {
            IpcResponse::Ok => Ok(()),
            IpcResponse::Err { message } => Err(message),
            IpcResponse::State { .. } => Ok(()),
        }
    }

    fn send_request(&self, req: &IpcRequest) -> Result<IpcResponse, String> {
        let addr = format!("127.0.0.1:{}", self.port);
        let mut stream =
            TcpStream::connect(&addr).map_err(|e| format!("Koneksi IPC gagal: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

        let mut payload =
            serde_json::to_string(req).map_err(|e| format!("IPC encode error: {e}"))?;
        payload.push('\n');
        stream
            .write_all(payload.as_bytes())
            .map_err(|e| format!("IPC write error: {e}"))?;
        let _ = stream.flush();

        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|e| format!("IPC read error: {e}"))?;

        serde_json::from_str(line.trim()).map_err(|e| format!("IPC decode error: {e}"))
    }
}

fn generate_session_token(port: u16) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let mixed = nanos ^ ((pid as u128) << 32) ^ ((port as u128) << 16);
    format!("{mixed:032x}")
}
