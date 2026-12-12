use super::*;
use serde_json::{Value, json};
use std::{
    io::{BufRead, Write},
    sync::mpsc,
    time::{Duration, Instant},
};
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn dog_cef_parent() -> *mut c_void;
    fn dog_cef_events();
    fn dog_cef_place(x: i32, y: i32, w: i32, h: i32, owner: i32, number: i32) -> i32;
    fn dog_cef_number(window: *mut c_void) -> i32;
}

#[cfg(target_os = "macos")]
pub const HOST: &str = "DogCodes Chromium.app/Contents/MacOS/DogCodes Chromium";
#[cfg(target_os = "linux")]
pub const HOST: &str = "dogcodes-chromium";
#[cfg(windows)]
pub const HOST: &str = "dogcodes-chromium.exe";

pub fn window_number(handle: RawWindowHandle) -> u64 {
    match handle {
        #[cfg(target_os = "macos")]
        RawWindowHandle::AppKit(v) => {
            // SAFETY: called synchronously with the live Tauri content view.
            unsafe { dog_cef_number(v.ns_view.as_ptr()) as u64 }
        }
        #[cfg(windows)]
        RawWindowHandle::Win32(v) => v.hwnd.get() as u64,
        #[cfg(target_os = "linux")]
        RawWindowHandle::Xlib(v) => v.window,
        _ => 0,
    }
}
pub fn run_if_requested() {
    run_helper();
    let Ok(path) = std::env::current_exe() else {
        return;
    };
    if !path.ends_with(HOST) {
        return;
    }
    let result = serve(&path);
    if let Err(error) = result {
        eprintln!("Browser host: {error}");
        std::process::exit(1)
    }
    std::process::exit(0)
}

fn tick(engine: &Engine) {
    engine.tick();
    #[cfg(target_os = "macos")]
    // SAFETY: the isolated process always runs serve on the main thread.
    unsafe {
        dog_cef_events()
    }
}

// DevTools emits bursts of network and console events while the parent
// isn't reading (in particular for background tabs). Diagnostics are
// best-effort, but replies, input, dialogs and frame ACKs must survive.
fn forward(tx: &mpsc::SyncSender<Vec<u8>>, data: &[u8]) {
    if let Err(mpsc::TrySendError::Full(packet)) = tx.try_send(data.to_vec()) {
        if let Ok(event) = serde_json::from_slice::<Value>(&packet)
            && event.get("id").is_none()
            && let Some(method) = event["method"].as_str()
            && (method.starts_with("Network.")
                || matches!(
                    method,
                    "Runtime.consoleAPICalled" | "Runtime.exceptionThrown"
                ))
        {
            return;
        }
        let _ = tx.send(packet);
    }
}

fn serve(exe: &Path) -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let cache = PathBuf::from(args.next().context("Missing profile")?).canonicalize()?;
    let parent: u64 = args
        .next()
        .context("Missing parent")?
        .to_string_lossy()
        .parse()?;
    let temporary = args.next().is_none_or(|arg| arg != "persistent");
    let root = exe.parent().unwrap();
    #[cfg(target_os = "macos")]
    let root = root.parent().unwrap().join("Frameworks");
    let engine = Engine::start(root.as_ref(), &cache, temporary)?;
    #[cfg(target_os = "macos")]
    // SAFETY: the application retains the panel until process exit.
    let handle = RawWindowHandle::AppKit(raw_window_handle::AppKitWindowHandle::new(
        std::ptr::NonNull::new(unsafe { dog_cef_parent() }).context("No content view")?,
    ));
    #[cfg(windows)]
    let handle = RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(
        std::num::NonZeroIsize::new(parent as isize).context("Missing HWND")?,
    ));
    #[cfg(target_os = "linux")]
    let handle = RawWindowHandle::Xlib(raw_window_handle::XlibWindowHandle::new(parent));
    for _ in 0..8 {
        tick(&engine);
        std::thread::sleep(Duration::from_millis(4));
    }
    let (output, rx) = mpsc::sync_channel::<Vec<u8>>(128);
    let writer = std::thread::spawn(move || {
        let mut stdout = std::io::stdout().lock();
        while let Ok(data) = rx.recv() {
            if stdout
                .write_all(&data)
                .and_then(|()| stdout.write_all(&[0]))
                .and_then(|()| stdout.flush())
                .is_err()
            {
                break;
            }
        }
    });
    let reply = output.clone();
    let view = engine.open(
        handle,
        (!temporary).then(|| cache.join("Default")),
        Box::new(move |data| forward(&reply, data)),
    )?;
    let (tx, commands) = mpsc::sync_channel(64);
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        loop {
            let mut bytes = Vec::new();
            match stdin.read_until(0, &mut bytes) {
                Ok(n) if n > 1 => {
                    bytes.pop();
                    if tx.send(bytes).is_err() {
                        return;
                    }
                }
                _ => return,
            }
        }
    });
    let mut shown = None;
    let mut layout = [0; 4];
    loop {
        tick(&engine);
        let timeout = if shown.is_some() { 4 } else { 12 };
        let data = match commands.recv_timeout(Duration::from_millis(timeout)) {
            Ok(data) => Some(data),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => None,
        };
        if shown.is_some_and(|last: Instant| last.elapsed() > Duration::from_secs(2)) {
            shown = None;
            layout = [0; 4];
            view.layout(layout);
            #[cfg(target_os = "macos")]
            // SAFETY: see panel creation above.
            unsafe {
                dog_cef_place(0, 0, 0, 0, 0, 0);
            }
        }
        let Some(data) = data else { continue };
        let request: Value = serde_json::from_slice(&data)?;
        let method = request["method"].as_str().unwrap_or_default();
        if method == "Browser.close" {
            break;
        }
        if method == "DogCodes.layout" {
            let rect: [i32; 4] = serde_json::from_value(request["params"]["rect"].clone())?;
            let [x, y, w, h] = rect;
            shown = (w > 0 && h > 0).then(Instant::now);
            #[cfg(target_os = "macos")]
            // SAFETY: event loop thread, finite integer bounds from the host.
            let visible = unsafe {
                dog_cef_place(
                    x,
                    y,
                    w,
                    h,
                    request["params"]["owner"].as_i64().unwrap_or(0) as i32,
                    parent as i32,
                ) != 0
            };
            #[cfg(not(target_os = "macos"))]
            let visible = w > 0 && h > 0;
            if rect != layout {
                layout = rect;
                view.layout(if cfg!(target_os = "macos") {
                    [0, 0, w, h]
                } else {
                    rect
                });
            }
            output.send(serde_json::to_vec(
                &json!({"id":request["id"],"result":{"visible":visible}}),
            )?)?;
        } else if !view.command(&data) {
            output.send(serde_json::to_vec(
                &json!({"id":request["id"],"error":{"message":"Rejected CEF message"}}),
            )?)?;
        }
    }
    drop(view);
    for _ in 0..80 {
        tick(&engine);
        std::thread::sleep(Duration::from_millis(5));
    }
    engine.shutdown();
    drop(output);
    drop(writer);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_drops_diagnostics_but_keeps_control_messages() {
        let (tx, rx) = mpsc::sync_channel(1);
        forward(&tx, br#"{"id":1}"#);
        for _ in 0..512 {
            forward(&tx, br#"{"method":"Network.dataReceived"}"#);
        }
        let writer = std::thread::spawn(move || {
            forward(&tx, br#"{"method":"Page.javascriptDialogOpening"}"#);
            forward(&tx, br#"{"id":2}"#);
        });
        assert_eq!(rx.recv().unwrap(), br#"{"id":1}"#);
        assert_eq!(
            rx.recv().unwrap(),
            br#"{"method":"Page.javascriptDialogOpening"}"#
        );
        assert_eq!(rx.recv().unwrap(), br#"{"id":2}"#);
        writer.join().unwrap();
    }
}
