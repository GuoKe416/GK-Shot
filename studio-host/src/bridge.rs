//! Private, single-connection transport for Studio services and the WebView2 resource handler.
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use wry::{
    http::{Request, Response},
    RequestAsyncResponder,
};

type Pending = Arc<Mutex<HashMap<u64, RequestAsyncResponder>>>;
#[derive(Clone)]
pub struct Bridge {
    stream: Arc<Mutex<TcpStream>>,
    pending: Pending,
}
impl Bridge {
    pub fn start(
        root: &Path,
        proxy: EventLoopProxy<Value>,
        displays: Value,
    ) -> io::Result<(Self, Child)> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| io::Error::other("No random source"))?;
        let key: String = bytes.iter().map(|v| format!("{v:02x}")).collect();
        let mut child = Command::new(root.join("runtime/node.exe"))
            .arg(root.join("service/boot.mjs"))
            .args(std::env::args_os().skip(1))
            .env("GK_STUDIO_PORT", listener.local_addr()?.port().to_string())
            .env("GK_STUDIO_HANDSHAKE", &key)
            .env("GK_STUDIO_HOST", std::env::current_exe()?)
            .env("GK_DISPLAYS", displays.to_string())
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .creation_flags(0x08000000)
            .spawn()?;
        listener.set_nonblocking(true)?;
        let start = Instant::now();
        let mut input = loop {
            if let Some(status) = child.try_wait()? {
                return Err(io::Error::other(format!(
                    "Studio services exited: {status}"
                )));
            }
            if start.elapsed() > Duration::from_secs(18) {
                let _ = child.kill();
                return Err(io::Error::other("Studio handshake timed out"));
            }
            match listener.accept() {
                Ok((mut s, _)) => {
                    s.set_nonblocking(false)?;
                    s.set_read_timeout(Some(Duration::from_millis(500)))?;
                    let mut auth = [0; 64];
                    if s.read_exact(&mut auth).is_ok() && auth == key.as_bytes() {
                        break s;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(e) => return Err(e),
            }
        };
        input.set_read_timeout(None)?;
        input.set_nodelay(true)?;
        let bridge = Self {
            stream: Arc::new(Mutex::new(input.try_clone()?)),
            pending: Default::default(),
        };
        let pending = bridge.pending.clone();
        thread::spawn(move || {
            while let Ok((header, body)) = read_message(&mut input) {
                if let Some(req) = header["reply"].as_u64() {
                    let responder = pending.lock().unwrap().remove(&req);
                    if let Some(r) = responder {
                        let mut res = Response::builder()
                            .status(header["status"].as_u64().unwrap_or(200) as u16);
                        if let Some(headers) = header["headers"].as_object() {
                            for (k, v) in headers {
                                if let Some(v) = v.as_str() {
                                    res = res.header(k, v);
                                }
                            }
                        }
                        r.respond(res.body(body).unwrap_or_else(|_| {
                            Response::builder().status(500).body(Vec::new()).unwrap()
                        }));
                    }
                } else if proxy.send_event(header).is_err() {
                    break;
                }
            }
            let _ = proxy.send_event(json!({"op":"disconnect"}));
        });
        Ok((bridge, child))
    }
    pub fn send(&self, msg: Value) {
        let _ = self.write(msg, &[]);
    }
    fn write(&self, msg: Value, body: &[u8]) -> io::Result<()> {
        let json = serde_json::to_vec(&msg)?;
        let mut s = self.stream.lock().unwrap();
        s.write_all(&(json.len() as u32).to_le_bytes())?;
        s.write_all(&(body.len() as u32).to_le_bytes())?;
        s.write_all(&json)?;
        s.write_all(body)
    }
    pub fn resource(&self, id: u64, req: Request<Vec<u8>>, res: RequestAsyncResponder) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let key = NEXT.fetch_add(1, Ordering::Relaxed);
        let msg = json!({"op":"resource","id":id,"request":key,"url":req.uri().path_and_query().map(|s|s.as_str()),"method":req.method().as_str(),"range":req.headers().get("range").and_then(|v|v.to_str().ok())});
        self.pending.lock().unwrap().insert(key, res);
        if self.write(msg, req.body()).is_err() {
            if let Some(r) = self.pending.lock().unwrap().remove(&key) {
                r.respond(
                    Response::builder()
                        .status(503)
                        .body(Vec::<u8>::new())
                        .unwrap(),
                );
            }
        }
    }
}
fn read_message(input: &mut TcpStream) -> io::Result<(Value, Vec<u8>)> {
    let mut h = [0; 8];
    input.read_exact(&mut h)?;
    let a = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
    let b = u32::from_le_bytes(h[4..].try_into().unwrap()) as usize;
    if a > 32 * 1024 * 1024 || b > 512 * 1024 * 1024 {
        return Err(io::Error::other("Studio message too large"));
    }
    let mut json = vec![0; a];
    let mut body = vec![0; b];
    input.read_exact(&mut json)?;
    input.read_exact(&mut body)?;
    Ok((serde_json::from_slice(&json)?, body))
}
