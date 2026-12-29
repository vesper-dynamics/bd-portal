//! Real settings and request methods against the disposable private session.
use bd_portal::{
    choice::Dict,
    settings::{NAMESPACE, OBJECT},
};
use bd_theme::{Theme, settings::ThemeStore};
use futures_util::StreamExt;
use std::{collections::HashMap, path::PathBuf, time::Duration};
use tokio::time::{sleep, timeout};
use zbus::{
    Connection, Proxy,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};
const NAME: &str = "org.freedesktop.impl.portal.desktop.babydragon";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let socket = std::env::var("BD_PRIVATE_BUS")?;
    assert_eq!(address, format!("unix:path={socket}"));
    let conn = zbus::connection::Builder::address(address.as_str())?
        .name("org.freedesktop.portal.Desktop")?
        .build()
        .await?;
    let settings = Proxy::new(&conn, NAME, OBJECT, "org.freedesktop.impl.portal.Settings").await?;
    let scheme: OwnedValue = settings.call("Read", &(NAMESPACE, "color-scheme")).await?;
    assert_eq!(u32::try_from(scheme)?, 1);
    let accent: OwnedValue = settings.call("Read", &(NAMESPACE, "accent-color")).await?;
    let rgb: (f64, f64, f64) = Value::from(accent).try_into()?;
    assert!((0.0..=1.0).contains(&rgb.0));
    let all: HashMap<String, Dict> = settings
        .call("ReadAll", &(vec!["org.freedesktop.*"],))
        .await?;
    assert_eq!(all[NAMESPACE].len(), 2);
    let unmatched: HashMap<String, Dict> = settings.call("ReadAll", &(vec!["unrelated"],)).await?;
    assert!(unmatched.is_empty());
    assert!(
        settings
            .call::<_, _, OwnedValue>("Read", &(NAMESPACE, "unavailable"))
            .await
            .is_err()
    );
    assert_eq!(settings.get_property::<u32>("version").await?, 2);
    let mut signals = settings.receive_signal("SettingChanged").await?;
    // Explicit test fixture only; the backend itself does not write settings.
    let store = ThemeStore::user().expect("Private XDG test config");
    store.write(Theme::Dawn)?;
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..2 {
        let message = timeout(Duration::from_secs(4), signals.next())
            .await?
            .expect("Signal");
        let (namespace, key, value): (String, String, OwnedValue) = message.body().deserialize()?;
        assert_eq!(namespace, NAMESPACE);
        if key == "color-scheme" {
            assert_eq!(u32::try_from(value)?, 2);
        }
        seen.insert(key);
    }
    assert_eq!(seen.len(), 2);
    let scheme: OwnedValue = settings.call("Read", &(NAMESPACE, "color-scheme")).await?;
    assert_eq!(u32::try_from(scheme)?, 2);
    println!(
        "PASS actual Settings Read/ReadAll, version, unknown-name refusal and two SettingChanged signals"
    );
    if std::env::args().nth(1).as_deref() != Some("--chooser") {
        return Ok(());
    }
    let root = PathBuf::from(std::env::var("TMPROOT")?);
    let handle = OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/request/fixture/one")?;
    let call = {
        let conn = conn.clone();
        let handle = handle.clone();
        let mut bytes = root.join("fixture").to_string_lossy().as_bytes().to_vec();
        bytes.push(0);
        let options = Dict::from([(
            "current_folder".into(),
            OwnedValue::try_from(Value::from(bytes))?,
        )]);
        tokio::spawn(async move {
            let chooser = Proxy::new(
                &conn,
                NAME,
                OBJECT,
                "org.freedesktop.impl.portal.FileChooser",
            )
            .await?;
            chooser
                .call::<_, _, (u32, Dict)>(
                    "OpenFile",
                    &(
                        handle,
                        "org.example.Fixture",
                        "",
                        "Synthetic document selection",
                        options,
                    ),
                )
                .await
        })
    };
    let request = Proxy::new(
        &conn,
        NAME,
        handle.as_str(),
        "org.freedesktop.impl.portal.Request",
    )
    .await?;
    let introspect = Proxy::new(
        &conn,
        NAME,
        handle.as_str(),
        "org.freedesktop.DBus.Introspectable",
    )
    .await?;
    let mut ready = false;
    for _ in 0..100 {
        if introspect
            .call::<_, _, String>("Introspect", &())
            .await
            .is_ok_and(|xml| xml.contains("org.freedesktop.impl.portal.Request"))
        {
            ready = true;
            break;
        }
        sleep(Duration::from_millis(30)).await;
    }
    assert!(ready, "request object was not exported");
    let outsider = Connection::session().await?;
    let proxy = Proxy::new(
        &outsider,
        NAME,
        handle.as_str(),
        "org.freedesktop.impl.portal.Request",
    )
    .await?;
    assert!(proxy.call::<_, _, ()>("Close", &()).await.is_err());
    // Wait for the script's own private compositor to verify that the real
    // chooser mapped before sending Close as the actual gateway owner.
    std::fs::write(root.join("request-ready"), b"ready")?;
    for _ in 0..200 {
        if root.join("cancel-now").exists() {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    assert!(root.join("cancel-now").exists());
    request.call::<_, _, ()>("Close", &()).await?;
    let (code, results) = timeout(Duration::from_secs(5), call).await???;
    assert_eq!(code, 1);
    assert!(results.is_empty());
    assert!(
        introspect
            .call::<_, _, String>("Introspect", &())
            .await
            .is_err()
    );
    println!(
        "PASS native chooser Request.Close, unrelated sender refusal, response 1 and request unexport"
    );
    Ok(())
}
