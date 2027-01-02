//! Opt-in backend; never register services on, or connect to, the host bus.
mod backend;
mod chooser;
mod display;
mod helpers;
use bd_portal::settings::{OBJECT, Settings};
use bd_session::{link::Link, private_bus::PrivateBus};
use bd_theme::settings::ThemeStore;
use std::{collections::BTreeMap, io::Read, time::Duration};
use tokio::sync::watch;
const SERVICE: &str = "org.freedesktop.impl.portal.desktop.babydragon";
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let outcome = match args.as_slice() {
        [a] if a == "--private-bus" => service(),
        [a] if a == "--permission-store" => helper(helpers::permission_store),
        [a] if a == "--frontend" => helper(helpers::frontend),
        [a] if a == "--chooser" => run_chooser(),
        [a] if a == "--help" || a == "-h" => {
            println!(
                "xdg-desktop-portal-babydragon --private-bus | --permission-store | --frontend\nExplicit private Baby Dragon backend: Settings and native reviewed file chooser. No host registration.\nThe other two run the system's own permission store and portal for the same private session."
            );
            Ok(())
        }
        _ => Err("Use --private-bus inside the explicit Baby Dragon private session.".into()),
    };
    if let Err(e) = outcome {
        eprintln!("{e}");
        std::process::exit(2);
    }
}
fn helper(
    run: fn(&PrivateBus) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let bus = PrivateBus::from_environment()?;
    display::check()?;
    run(&bus)
}
fn run_chooser() -> Result<(), Box<dyn std::error::Error>> {
    PrivateBus::from_environment()?;
    display::check()?;
    if std::env::var_os("DISPLAY").is_some() {
        return Err("X11 chooser fallback forbidden".into());
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .take((bd_portal::choice::MAX_IPC + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > bd_portal::choice::MAX_IPC {
        return Err("Chooser request too large".into());
    }
    let spec = serde_json::from_slice(&bytes)?;
    let selection = chooser::run(spec)?;
    println!("{}", serde_json::to_string(&selection)?);
    Ok(())
}
fn service() -> Result<(), Box<dyn std::error::Error>> {
    let private = PrivateBus::from_environment()?;
    let mut session = Link::from_environment()?;
    let store = ThemeStore::user().ok_or("No explicit appearance config directory")?;
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(async move {
            let settings = Settings::new(&store);
            let (shutdown, rx) = watch::channel(false);
            let chooser = backend::FileChooser::new(rx);
            let slot = chooser.slot();
            let conn = zbus::connection::Builder::address(private.address())?
                .name(SERVICE)?
                .serve_at(OBJECT, settings.clone())?
                .serve_at(OBJECT, chooser)?
                .build()
                .await?;
            let emitter = zbus::object_server::SignalEmitter::new(&conn, OBJECT)?;
            if let Some(session) = &mut session {
                session.ready(None, BTreeMap::new())?;
            }
            let mut ticks = tokio::time::interval(Duration::from_millis(400));
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
            loop {
                tokio::select! {
                    _=tokio::signal::ctrl_c()=>break,
                    _=term.recv()=>break,
                _=conn.closed()=>break,
                    _=ticks.tick()=>{
                        // Nothing is asked of it, but it must not fill up.
                        if session.as_mut().is_some_and(|session| session.poll().is_err()){session=None;}
                        if settings.refresh(&store,&emitter).await.is_err(){break;}}
                }
            }
            shutdown.send_replace(true);
            let _ = tokio::time::timeout(Duration::from_secs(2), slot.acquire()).await;
            Ok::<_, Box<dyn std::error::Error>>(())
        })
}
