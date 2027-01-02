//! Backend interface and request lifecycle: one dialog at a time, authenticated
//! gateway sender, explicit cancellation, bounded child protocol.
use bd_portal::choice::{Dict, MAX_IPC, Mode, Selection, Spec, verify};
use bd_session::environment::{PRIVATE_BUS, remove_secrets};
use std::{process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::{Semaphore, watch},
};
use zbus::{
    Connection, fdo, interface,
    message::Header,
    names::BusName,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};
const GATEWAY: &str = "org.freedesktop.portal.Desktop";
type Reply = (u32, Dict);
const TIMEOUT: Duration = Duration::from_secs(300);
fn response(code: u32) -> Reply {
    (code, Dict::new())
}

pub struct FileChooser {
    slot: Arc<Semaphore>,
    shutdown: watch::Receiver<bool>,
}
impl FileChooser {
    pub fn new(shutdown: watch::Receiver<bool>) -> Self {
        Self {
            slot: Arc::new(Semaphore::new(1)),
            shutdown,
        }
    }
    pub fn slot(&self) -> Arc<Semaphore> {
        self.slot.clone()
    }
    // The backend method signature is fixed by the FreeDesktop D-Bus interface.
    #[allow(clippy::too_many_arguments)]
    async fn run(
        &self,
        mode: Mode,
        handle: OwnedObjectPath,
        app_id: &str,
        title: &str,
        options: Dict,
        conn: &Connection,
        header: Header<'_>,
    ) -> Reply {
        if *self.shutdown.borrow() {
            return response(2);
        }
        let Some(sender) = header.sender().map(ToString::to_string) else {
            return response(2);
        };
        if !gateway_is_owner(conn, &sender).await {
            return response(2);
        }
        // Restrict exported request objects to the official request subtree.
        if !handle
            .as_str()
            .starts_with("/org/freedesktop/portal/desktop/request/")
            || handle.as_str().len() > 512
        {
            return response(2);
        }
        let Ok(spec) = Spec::parse(app_id, title, mode, &options) else {
            return response(2);
        };
        if crate::display::check().is_err() {
            return response(2);
        }
        let Ok(_permit) = self.slot.try_acquire() else {
            return response(2);
        };
        let (cancel, rx) = watch::channel(false);
        let request = Request {
            owner: sender.clone(),
            cancel,
        };
        let server = conn.object_server();
        if !matches!(server.at(handle.as_str(), request).await, Ok(true)) {
            return response(2);
        }
        let result = run_dialog(&spec, conn, &sender, rx, self.shutdown.clone()).await;
        let _ = server.remove::<Request, _>(handle.as_str()).await;
        result
    }
}
#[interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooser {
    // The backend method signature is fixed by the FreeDesktop D-Bus interface.
    #[allow(clippy::too_many_arguments)]
    async fn open_file(
        &self,
        handle: OwnedObjectPath,
        app_id: &str,
        _parent_window: &str,
        title: &str,
        options: Dict,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> Reply {
        self.run(Mode::OpenFile, handle, app_id, title, options, conn, header)
            .await
    }
    // The backend method signature is fixed by the FreeDesktop D-Bus interface.
    #[allow(clippy::too_many_arguments)]
    async fn save_file(
        &self,
        handle: OwnedObjectPath,
        app_id: &str,
        _parent_window: &str,
        title: &str,
        options: Dict,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> Reply {
        self.run(Mode::SaveFile, handle, app_id, title, options, conn, header)
            .await
    }
    // The backend method signature is fixed by the FreeDesktop D-Bus interface.
    #[allow(clippy::too_many_arguments)]
    async fn save_files(
        &self,
        handle: OwnedObjectPath,
        app_id: &str,
        _parent_window: &str,
        title: &str,
        options: Dict,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> Reply {
        self.run(
            Mode::SaveFiles,
            handle,
            app_id,
            title,
            options,
            conn,
            header,
        )
        .await
    }
}

async fn gateway_is_owner(conn: &Connection, sender: &str) -> bool {
    let Ok(proxy) = fdo::DBusProxy::new(conn).await else {
        return false;
    };
    let Ok(name) = BusName::try_from(GATEWAY) else {
        return false;
    };
    proxy
        .get_name_owner(name)
        .await
        .is_ok_and(|n| n.as_str() == sender)
}
struct Request {
    owner: String,
    cancel: watch::Sender<bool>,
}
#[interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    fn close(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        if !header.sender().is_some_and(|s| s.as_str() == self.owner) {
            return Err(fdo::Error::AccessDenied(
                "Only request owner may close".into(),
            ));
        }
        self.cancel.send_replace(true);
        Ok(())
    }
}
async fn lost_gateway(conn: &Connection, sender: &str) {
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if !gateway_is_owner(conn, sender).await {
            return;
        }
    }
}
async fn run_dialog(
    spec: &Spec,
    conn: &Connection,
    sender: &str,
    mut cancel: watch::Receiver<bool>,
    mut shutdown: watch::Receiver<bool>,
) -> Reply {
    if *cancel.borrow() || *shutdown.borrow() {
        return response(1);
    }
    let Ok(bytes) = serde_json::to_vec(spec) else {
        return response(2);
    };
    if bytes.len() > MAX_IPC {
        return response(2);
    }
    let Ok(exe) = std::env::current_exe() else {
        return response(2);
    };
    let mut command = Command::new(exe);
    command.arg("--chooser");
    remove_secrets(command.as_std_mut());
    // The chooser checks for itself that it is in a private session.
    if let Some(bus) = std::env::var_os(PRIVATE_BUS) {
        command.env(PRIVATE_BUS, bus);
    }
    let Ok(mut child) = command
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return response(2);
    };
    let Some(mut stdin) = child.stdin.take() else {
        return response(2);
    };
    let Some(stdout) = child.stdout.take() else {
        return response(2);
    };
    let interaction = async {
        stdin.write_all(&bytes).await?;
        stdin.shutdown().await?;
        drop(stdin);
        let mut output = Vec::new();
        stdout
            .take((MAX_IPC + 1) as u64)
            .read_to_end(&mut output)
            .await?;
        if output.len() > MAX_IPC {
            return Err(std::io::Error::other("Oversized chooser response"));
        }
        if !child.wait().await?.success() {
            return Err(std::io::Error::other("Chooser failed"));
        }
        serde_json::from_slice::<Option<Selection>>(&output).map_err(std::io::Error::other)
    };
    let result = tokio::select! {
        biased;
        _=cancel.changed()=>Err(1),
        _=shutdown.changed()=>Err(1),
        _=lost_gateway(conn,sender)=>Err(1),
        _=tokio::time::sleep(TIMEOUT)=>Err(1),
        x=interaction=>x.map_err(|_|2),
    };
    match result {
        Ok(Some(choice)) => {
            if *cancel.borrow() || *shutdown.borrow() || !gateway_is_owner(conn, sender).await {
                return response(1);
            }
            let Ok(uris) = verify(spec, &choice) else {
                return response(2);
            };
            let Ok(value) = OwnedValue::try_from(Value::from(uris)) else {
                return response(2);
            };
            let mut results = Dict::from([("uris".into(), value)]);
            if matches!(spec.mode, Mode::OpenFile | Mode::OpenFolder) {
                results.insert("writable".into(), OwnedValue::from(false));
            }
            if let Some(index) = choice.filter
                && let Some(filter) = spec.filters.get(index)
                && let Ok(value) = OwnedValue::try_from(Value::from(filter.clone()))
            {
                results.insert("current_filter".into(), value);
            }
            (0, results)
        }
        Ok(None) => response(1),
        Err(code) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            response(code)
        }
    }
}
