//! Starts a hidden browser and talks to it over the DevTools protocol.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{process::Child, sync::mpsc, sync::oneshot};
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};

use crate::Error;

type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>;

/// A hidden browser with its own empty profile. It never sees the user's tabs, cookies or history.
pub struct Browser {
    process: Child,
    connection: Connection,
    _profile: tempfile::TempDir,
}

#[derive(Clone)]
struct Connection {
    send: mpsc::UnboundedSender<Message>,
    waiting: Waiting,
    next: Arc<AtomicU64>,
}

/// One page of a fixed size.
pub struct Page {
    connection: Connection,
    session: String,
    width: u32,
    height: u32,
}

/// Where Edge or Chrome usually lives. `TAKEWORKS_BROWSER` wins.
fn find_browser() -> Option<PathBuf> {
    if let Some(chosen) = std::env::var_os("TAKEWORKS_BROWSER") {
        return Some(chosen.into());
    }
    let mut places: Vec<PathBuf> = Vec::new();
    for root in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"].iter().filter_map(std::env::var_os) {
        places.push(Path::new(&root).join(r"Microsoft\Edge\Application\msedge.exe"));
        places.push(Path::new(&root).join(r"Google\Chrome\Application\chrome.exe"));
    }
    for unix in ["/usr/bin/microsoft-edge", "/usr/bin/google-chrome", "/usr/bin/chromium"] {
        places.push(unix.into());
    }
    places.into_iter().find(|p| p.is_file())
}

impl Browser {
    /// `only`: the one address the pages may reach, for pages an agent wrote. `None` lets them reach the web.
    pub async fn open(only: Option<&str>) -> Result<Self, Error> {
        // now and then Edge starts and never answers; a second start with a fresh profile works
        match Self::start(only).await {
            Err(Error::Browser(_)) => Self::start(only).await,
            result => result,
        }
    }

    async fn start(only: Option<&str>) -> Result<Self, Error> {
        let program = find_browser().ok_or(Error::NoBrowser)?;
        let profile = tempfile::tempdir()?;
        let mut command = tokio::process::Command::new(program);
        command
            .args(["--headless=new", "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check"])
            .args(["--hide-scrollbars", "--mute-audio", "--force-color-profile=srgb", "--force-device-scale-factor=1"])
            .args(["--disable-extensions", "--disable-sync", "--disable-background-networking"])
            // every page keeps drawing at full speed although nobody looks at it
            .args(["--disable-background-timer-throttling", "--disable-renderer-backgrounding"])
            .args(["--disable-backgrounding-occluded-windows"])
            .arg(format!("--user-data-dir={}", profile.path().display()));
        if let Some(address) = only {
            // everything else is sent to a port where nothing answers
            command.arg("--proxy-server=127.0.0.1:9");
            command.arg(format!("--proxy-bypass-list=<-loopback>;{address}"));
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // no console window
        let process = command
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let address = Self::address(&profile.path().join("DevToolsActivePort")).await?;
        let connection = Connection::open(&address).await?;
        Ok(Self { process, connection, _profile: profile })
    }

    /// The browser writes the port it chose into its profile folder.
    async fn address(file: &Path) -> Result<String, Error> {
        for _ in 0..200 {
            if let Ok(text) = tokio::fs::read_to_string(file).await
                && let Some((port, path)) = text.split_once('\n')
                && !path.trim().is_empty()
            {
                return Ok(format!("ws://127.0.0.1:{}{}", port.trim(), path.trim()));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Err(Error::Browser("the browser did not start".into()))
    }

    /// Opens an empty page. `script` runs before anything the page itself contains.
    pub async fn page(&self, width: u32, height: u32, script: &str) -> Result<Page, Error> {
        let c = &self.connection;
        // a window of its own, so that no page is hidden behind another and slowed down
        let window = json!({"url": "about:blank", "width": width, "height": height, "newWindow": true});
        let target = c.call(None, "Target.createTarget", window).await?["targetId"].clone();
        let attached = c.call(None, "Target.attachToTarget", json!({"targetId": target, "flatten": true})).await?;
        let session = attached["sessionId"].as_str().unwrap_or_default().to_owned();
        let page = Page { connection: c.clone(), session, width, height };
        page.call("Page.enable", json!({})).await?;
        let size = json!({"width": width, "height": height, "deviceScaleFactor": 1, "mobile": false});
        page.call("Emulation.setDeviceMetricsOverride", size).await?;
        page.call("Page.addScriptToEvaluateOnNewDocument", json!({"source": script})).await?;
        Ok(page)
    }

    /// Closes the browser and waits, so its profile folder can be removed.
    pub async fn close(mut self) {
        let _ =
            tokio::time::timeout(Duration::from_secs(3), self.connection.call(None, "Browser.close", json!({}))).await;
        if tokio::time::timeout(Duration::from_secs(5), self.process.wait()).await.is_err() {
            let _ = self.process.kill().await;
        }
    }
}

impl Connection {
    async fn open(address: &str) -> Result<Self, Error> {
        // a full-size photo arrives as one message
        let size = WebSocketConfig::default().max_message_size(Some(256 << 20)).max_frame_size(Some(256 << 20));
        let (socket, _) = tokio_tungstenite::connect_async_with_config(address, Some(size), true)
            .await
            .map_err(|e| Error::Browser(e.to_string()))?;
        let (mut out, mut incoming) = socket.split();
        let (send, mut outgoing) = mpsc::unbounded_channel::<Message>();
        let waiting: Waiting = Arc::default();
        let answers = waiting.clone();
        tokio::spawn(async move {
            while let Some(m) = outgoing.recv().await {
                if out.send(m).await.is_err() {
                    break;
                }
            }
        });
        tokio::spawn(async move {
            while let Some(Ok(message)) = incoming.next().await {
                let Message::Text(text) = message else { continue };
                let Ok(answer) = serde_json::from_str::<Value>(&text) else { continue };
                let asked = answer["id"].as_u64().and_then(|id| answers.lock().ok()?.remove(&id));
                if let Some(asked) = asked {
                    let _ = asked.send(answer);
                }
            }
            // the browser is gone: everyone still waiting gets an error instead of hanging
            if let Ok(mut all) = answers.lock() {
                all.clear();
            }
        });
        Ok(Self { send, waiting, next: Arc::default() })
    }

    async fn call(&self, session: Option<&str>, method: &str, params: Value) -> Result<Value, Error> {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (tell, answer) = oneshot::channel();
        self.waiting.lock().map_err(|_| Error::Browser("lost the browser".into()))?.insert(id, tell);
        let mut message = json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            message["sessionId"] = session.into();
        }
        let gone = || Error::Browser("the browser closed unexpectedly".into());
        self.send.send(Message::text(message.to_string())).map_err(|_| gone())?;
        let mut answer = answer.await.map_err(|_| gone())?;
        match answer.get("error") {
            Some(e) => Err(Error::Browser(format!("{method}: {}", e["message"].as_str().unwrap_or("failed")))),
            None => Ok(answer["result"].take()),
        }
    }
}

impl Page {
    async fn call(&self, method: &str, params: Value) -> Result<Value, Error> {
        self.connection.call(Some(&self.session), method, params).await
    }

    /// Opens an address and waits until the page and everything it links to is loaded.
    pub async fn go(&self, address: &str, limit: Duration) -> Result<(), Error> {
        let answer = self.call("Page.navigate", json!({"url": address})).await?;
        if let Some(reason) = answer["errorText"].as_str().filter(|x| !x.is_empty()) {
            return Err(Error::Page(reason.into()));
        }
        let loaded = async {
            while self.run("return location.href!='about:blank'&&document.readyState=='complete'", json!({})).await?
                != Value::Bool(true)
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Ok(())
        };
        tokio::time::timeout(limit, loaded).await.unwrap_or(Err(Error::Slow))
    }

    /// Runs the body of an async function. The fields of `values` are its arguments.
    pub async fn run(&self, body: &str, values: Value) -> Result<Value, Error> {
        let names = values.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(",")).unwrap_or_default();
        let expression = format!("(async({{{names}}})=>{{{body}\n}})({values})");
        let options = json!({"expression": expression, "awaitPromise": true, "returnByValue": true});
        let mut answer = self.call("Runtime.evaluate", options).await?;
        if let Some(e) = answer.get("exceptionDetails") {
            let text = e["exception"]["description"].as_str().or(e["text"].as_str()).unwrap_or("script failed");
            return Err(Error::Page(text.chars().take(300).collect()));
        }
        Ok(answer["result"]["value"].take())
    }

    /// A JPEG of the page, `width` pixels wide.
    pub async fn photo(&self, width: u32, quality: u8) -> Result<Vec<u8>, Error> {
        let scale = f64::from(width) / f64::from(self.width);
        let clip = json!({"x": 0, "y": 0, "width": self.width, "height": self.height, "scale": scale});
        self.capture(json!({"format": "jpeg", "quality": quality, "clip": clip, "optimizeForSpeed": true})).await
    }

    /// A JPEG of what is on screen now, wherever the page is scrolled to.
    pub async fn screen(&self, quality: u8) -> Result<Vec<u8>, Error> {
        self.capture(json!({"format": "jpeg", "quality": quality})).await
    }

    async fn capture(&self, options: Value) -> Result<Vec<u8>, Error> {
        let answer = self.call("Page.captureScreenshot", options).await?;
        base64::engine::general_purpose::STANDARD
            .decode(answer["data"].as_str().unwrap_or_default())
            .map_err(|e| Error::Browser(e.to_string()))
    }
}
