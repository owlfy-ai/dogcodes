//! The native boundary for the optional Chromium view. All CEF objects stay
//! on the isolated browser process UI thread. No CEF binary is linked into the application.
use anyhow::{Context, Result, ensure};
use cef_dll_sys::*;
use libloading::Library;
use raw_window_handle::RawWindowHandle;
use std::{
    ffi::{CStr, CString, c_void},
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::atomic::{AtomicUsize, Ordering},
};
mod host;
pub use host::{HOST, run_if_requested, window_number};

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn dog_cef_prepare() -> i32;
    fn dog_cef_layout(view: *mut c_void, x: i32, y: i32, w: i32, h: i32);
}
#[cfg(target_os = "macos")]
pub const LIB: &str = "Chromium Embedded Framework.framework/Chromium Embedded Framework";
#[cfg(windows)]
pub const LIB: &str = "libcef.dll";
#[cfg(target_os = "linux")]
pub const LIB: &str = "libcef.so";
#[cfg(target_os = "macos")]
pub const HELPER: &str = "DogCodes Helper.app/Contents/MacOS/DogCodes Helper";
#[cfg(windows)]
pub const HELPER: &str = "dogcodes-cef-helper.exe";
#[cfg(target_os = "linux")]
pub const HELPER: &str = "dogcodes-cef-helper";

struct Args {
    raw: cef_main_args_t,
    #[cfg(unix)]
    _values: Vec<CString>,
    #[cfg(unix)]
    _argv: Vec<*mut std::ffi::c_char>,
}
fn args() -> Args {
    #[cfg(unix)]
    {
        let values: Vec<_> = std::env::args_os()
            .map(|s| CString::new(s.as_encoded_bytes()).unwrap())
            .collect();
        let mut argv: Vec<_> = values.iter().map(|v| v.as_ptr().cast_mut()).collect();
        argv.push(null_mut());
        Args {
            raw: cef_main_args_t {
                argc: values.len() as i32,
                argv: argv.as_mut_ptr(),
            },
            _values: values,
            _argv: argv,
        }
    }
    #[cfg(windows)]
    {
        // SAFETY: a null module name selects the running executable.
        Args {
            raw: cef_main_args_t {
                instance:
                    HINSTANCE(
                        unsafe {
                            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(
                                std::ptr::null(),
                            )
                        }
                        .cast(),
                    ),
            },
        }
    }
}
fn string(value: &mut [u16]) -> cef_string_t {
    cef_string_t {
        str_: value.as_mut_ptr(),
        length: value.len(),
        dtor: None,
    }
}
fn wide(path: &Path) -> Vec<u16> {
    path.to_string_lossy().encode_utf16().collect()
}

fn load(root: &Path) -> Result<Library> {
    // SAFETY: the installer verifies the pinned archive. Verify its C API
    // layout before using any generated structs, including in helpers.
    unsafe {
        #[cfg(windows)]
        let lib: Library =
            libloading::os::windows::Library::load_with_flags(root.join(LIB), 0x1100)?.into();
        #[cfg(unix)]
        let lib = Library::new(root.join(LIB))?;
        let hash = lib
            .get::<unsafe extern "C" fn(i32, i32) -> *const std::ffi::c_char>(b"cef_api_hash\0")?(
            15600, 0,
        );
        let expected = if cfg!(target_os = "macos") {
            "e01e9208f887490aa249d57f56761ab9c0c3f7ac"
        } else if cfg!(windows) {
            "8f211699a44daedd96ae2a89bbf3a8f2abc229f3"
        } else {
            "6dc09eb2834fe5b61d7d8c42bbb8d8c27a2bb1b6"
        };
        ensure!(
            !hash.is_null() && CStr::from_ptr(hash).to_bytes() == expected.as_bytes(),
            "Incompatible CEF ABI"
        );
        Ok(lib)
    }
}

fn run_helper() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if !exe.ends_with(HELPER) {
        return;
    }
    let root = exe
        .ancestors()
        .nth(Path::new(HELPER).components().count())
        .unwrap();
    let result = execute(root);
    if let Err(error) = &result {
        eprintln!("CEF helper: {error}");
    }
    std::process::exit(result.unwrap_or(1))
}
fn execute(root: &Path) -> Result<i32> {
    let args = args();
    // SAFETY: the helper runs before any desktop initialization. Keep the
    // validated libraries alive for the complete Chromium process lifetime.
    unsafe {
        #[cfg(target_os = "macos")]
        let sandbox = Library::new(
            root.join("Chromium Embedded Framework.framework/Libraries/libcef_sandbox.dylib"),
        )?;
        #[cfg(target_os = "macos")]
        let context = sandbox
            .get::<unsafe extern "C" fn(i32, *mut *mut std::ffi::c_char) -> *mut c_void>(
                b"cef_sandbox_initialize\0",
            )?(args.raw.argc, args.raw.argv);
        #[cfg(target_os = "macos")]
        ensure!(!context.is_null(), "CEF sandbox initialization failed");
        let lib = load(root)?;
        let result = lib.get::<unsafe extern "C" fn(
            *const cef_main_args_t,
            *mut cef_app_t,
            *mut c_void,
        ) -> i32>(b"cef_execute_process\0")?(&args.raw, null_mut(), null_mut());
        #[cfg(target_os = "macos")]
        sandbox.get::<unsafe extern "C" fn(*mut c_void)>(b"cef_sandbox_destroy\0")?(context);
        Ok(result)
    }
}
type Create = unsafe extern "C" fn(
    *const cef_window_info_t,
    *mut cef_client_t,
    *const cef_string_t,
    *const cef_browser_settings_t,
    *mut cef_dictionary_value_t,
    *mut cef_request_context_t,
) -> *mut cef_browser_t;
type ContextFn = unsafe extern "C" fn(
    *const cef_request_context_settings_t,
    *mut cef_request_context_handler_t,
) -> *mut cef_request_context_t;
struct Engine {
    create: Create,
    context: ContextFn,
    pump: unsafe extern "C" fn(),
    shutdown: unsafe extern "C" fn(),
    _local: std::marker::PhantomData<*mut ()>,
}
impl Engine {
    pub fn start(root: &Path, profiles: &Path, temporary: bool) -> Result<Self> {
        let args = args();
        let mut helper = wide(&root.join(HELPER));
        let mut cache = wide(profiles);
        let mut resources = wide(root);
        let mut locales = wide(&root.join("locales"));
        let mut bundle = wide(root.parent().and_then(Path::parent).unwrap_or(root));
        let mut framework = wide(&root.join("Chromium Embedded Framework.framework"));
        // SAFETY: CEF copies all borrowed strings before returning. Zero is
        // the documented default for these C configuration structures.
        unsafe {
            let lib = load(root)?;
            let engine = Self {
                create: *lib.get(b"cef_browser_host_create_browser_sync\0")?,
                context: *lib.get(b"cef_request_context_create_context\0")?,
                pump: *lib.get(b"cef_do_message_loop_work\0")?,
                shutdown: *lib.get(b"cef_shutdown\0")?,
                _local: std::marker::PhantomData,
            };
            let mut settings: cef_settings_t = zeroed();
            settings.size = size_of::<cef_settings_t>();
            settings.browser_subprocess_path = string(&mut helper);
            settings.root_cache_path = string(&mut cache);
            settings.command_line_args_disabled = 1;
            let mut service: Vec<u16> = "DogCodes Browser Safe Storage".encode_utf16().collect();
            let mut account: Vec<u16> = "codes.dog.desktop.browser".encode_utf16().collect();
            settings.keychain_service_name = string(&mut service);
            settings.keychain_account_name = string(&mut account);
            let application = if temporary {
                let ptr = object::<cef_app_t>(None);
                (*ptr).on_before_command_line_processing = Some(temporary_switches);
                ptr
            } else {
                null_mut()
            };
            settings.disable_signal_handlers = 1;
            if cfg!(target_os = "macos") {
                settings.main_bundle_path = string(&mut bundle);
                settings.framework_dir_path = string(&mut framework);
            } else {
                settings.resources_dir_path = string(&mut resources);
                settings.locales_dir_path = string(&mut locales);
            }
            #[cfg(target_os = "macos")]
            ensure!(
                dog_cef_prepare() == 1,
                "Could not configure Cocoa event dispatch"
            );
            let init = *lib.get::<unsafe extern "C" fn(
                *const cef_main_args_t,
                *const cef_settings_t,
                *mut cef_app_t,
                *mut c_void,
            ) -> i32>(b"cef_initialize\0")?;
            // Chromium registers process-lifetime destructors in the library.
            std::mem::forget(lib);
            ensure!(
                init(&args.raw, &settings, application, null_mut()) == 1,
                "CEF startup failed"
            );
            Ok(engine)
        }
    }
    pub fn tick(&self) {
        // SAFETY: Engine is UI-thread bound.
        unsafe { (self.pump)() }
    }
    pub fn shutdown(self) {
        // SAFETY: called once on the main thread after all views close.
        unsafe { (self.shutdown)() }
    }
    pub fn open(
        &self,
        parent: RawWindowHandle,
        profile: Option<PathBuf>,
        send: Sink,
    ) -> Result<View> {
        // SAFETY: all handles are obtained on the Tauri UI thread while
        // the parent window is alive. CEF retains the observer and client.
        unsafe {
            let mut info: cef_window_info_t = zeroed();
            info.size = size_of::<cef_window_info_t>();
            info.runtime_style = cef_runtime_style_t::CEF_RUNTIME_STYLE_ALLOY;
            info.bounds.width = 1;
            info.bounds.height = 1;
            match parent {
                #[cfg(target_os = "macos")]
                RawWindowHandle::AppKit(handle) => {
                    info.parent_view = handle.ns_view.as_ptr();
                    info.hidden = 1;
                }
                #[cfg(windows)]
                RawWindowHandle::Win32(handle) => {
                    info.parent_window = HWND(handle.hwnd.get() as *mut _);
                    info.style = 0x46000000;
                }
                #[cfg(target_os = "linux")]
                RawWindowHandle::Xlib(handle) => {
                    info.parent_window = handle.window;
                }
                _ => anyhow::bail!("Native Chromium requires a compatible window"),
            }
            let mut cfg: cef_browser_settings_t = zeroed();
            cfg.size = size_of::<cef_browser_settings_t>();
            let mut context: cef_request_context_settings_t = zeroed();
            context.size = size_of::<cef_request_context_settings_t>();
            let mut cache = profile.as_deref().map(wide);
            if let Some(value) = &mut cache {
                context.cache_path = string(value);
            }
            let ctx = (self.context)(&context, null_mut());
            ensure!(!ctx.is_null(), "CEF request context unavailable");
            let mut blank: Vec<u16> = "about:blank".encode_utf16().collect();
            let client = object::<cef_client_t>(None);
            let browser = (self.create)(&info, client, &string(&mut blank), &cfg, null_mut(), ctx);
            ensure!(!browser.is_null(), "CEF view unavailable");
            let host = (*browser).get_host.context("Missing host API")?(browser);
            release(browser);
            ensure!(!host.is_null(), "CEF host unavailable");
            let observer = object::<cef_dev_tools_message_observer_t>(Some(send));
            (*observer).on_dev_tools_message = Some(message);
            let registration = (*host)
                .add_dev_tools_message_observer
                .context("Missing observer API")?(host, observer);
            ensure!(!registration.is_null(), "CEF observer unavailable");
            let view = View { host, registration };
            view.layout([0; 4]);
            Ok(view)
        }
    }
}
struct View {
    host: *mut cef_browser_host_t,
    registration: *mut cef_registration_t,
}
impl View {
    pub fn command(&self, data: &[u8]) -> bool {
        // SAFETY: CEF consumes the message synchronously on the UI thread.
        unsafe {
            (*self.host).send_dev_tools_message.unwrap()(
                self.host,
                data.as_ptr().cast(),
                data.len(),
            ) != 0
        }
    }
    pub fn layout(&self, [x, y, w, h]: [i32; 4]) {
        // SAFETY: the retained browser host owns its window. No handle
        // escapes this call. Bounds are relative to the parent client area.
        unsafe {
            let view = (*self.host).get_window_handle.unwrap()(self.host);
            #[cfg(target_os = "macos")]
            dog_cef_layout(view, x, y, w, h);
            #[cfg(windows)]
            {
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                SetWindowPos(
                    view.0.cast(),
                    HWND_TOP,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE
                        | if w == 0 {
                            SWP_HIDEWINDOW
                        } else {
                            SWP_SHOWWINDOW
                        },
                );
            }
            #[cfg(target_os = "linux")]
            if let Ok(api) = x11_dl::xlib::Xlib::open() {
                let display = (api.XOpenDisplay)(std::ptr::null());
                if !display.is_null() {
                    if w > 0 && h > 0 {
                        (api.XMoveResizeWindow)(display, view, x, y, w as u32, h as u32);
                        (api.XMapRaised)(display, view);
                    } else {
                        (api.XUnmapWindow)(display, view);
                    }
                    (api.XCloseDisplay)(display);
                }
            }
        }
    }
}
impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: release our two retained CEF references exactly once.
        unsafe {
            release(self.registration);
            (*self.host).close_browser.unwrap()(self.host, 1);
            release(self.host);
        }
    }
}
type Sink = Box<dyn Fn(&[u8]) + Send + Sync>;
#[repr(C)]
struct Object<T> {
    api: T,
    refs: AtomicUsize,
    sink: Option<Sink>,
}
type Base = cef_base_ref_counted_t;
unsafe fn object<T>(sink: Option<Sink>) -> *mut T {
    // SAFETY: only called for CEF callback tables with Base as first field.
    unsafe {
        let ptr = Box::into_raw(Box::new(Object::<T> {
            api: zeroed(),
            refs: AtomicUsize::new(1),
            sink,
        }));
        *ptr.cast::<Base>() = Base {
            size: size_of::<T>(),
            add_ref: Some(add::<T>),
            release: Some(remove::<T>),
            has_one_ref: Some(one::<T>),
            has_at_least_one_ref: Some(any::<T>),
        };
        ptr.cast()
    }
}
unsafe fn release<T>(ptr: *mut T) {
    // SAFETY: all referenced CEF objects have a Base prefix.
    unsafe {
        let base = ptr.cast::<Base>();
        ((*base).release.unwrap())(base);
    }
}
fn refs<T>(ptr: *mut Base) -> &'static AtomicUsize {
    // SAFETY: callbacks run while CEF owns a reference to this allocation.
    unsafe { &(*ptr.cast::<Object<T>>()).refs }
}
unsafe extern "C" fn add<T>(ptr: *mut Base) {
    refs::<T>(ptr).fetch_add(1, Ordering::Relaxed);
}
unsafe extern "C" fn remove<T>(ptr: *mut Base) -> i32 {
    if refs::<T>(ptr).fetch_sub(1, Ordering::AcqRel) == 1 {
        // SAFETY: the last owner releases the Box allocated by object().
        unsafe { drop(Box::from_raw(ptr.cast::<Object<T>>())) };
        1
    } else {
        0
    }
}
unsafe extern "C" fn one<T>(ptr: *mut Base) -> i32 {
    i32::from(refs::<T>(ptr).load(Ordering::Acquire) == 1)
}
unsafe extern "C" fn any<T>(ptr: *mut Base) -> i32 {
    i32::from(refs::<T>(ptr).load(Ordering::Acquire) > 0)
}
unsafe extern "C" fn message(
    ptr: *mut cef_dev_tools_message_observer_t,
    _browser: *mut cef_browser_t,
    data: *const c_void,
    len: usize,
) -> i32 {
    // SAFETY: CEF supplies a borrowed buffer valid until this callback returns.
    unsafe {
        if let Some(sink) = &(*ptr.cast::<Object<cef_dev_tools_message_observer_t>>()).sink {
            sink(std::slice::from_raw_parts(data.cast(), len));
        }
    }
    1
}

// Temporary contexts have no persistent cookies or saved passwords. Keep
// their OS encryption provider independent of the user's login keychain.
unsafe extern "C" fn temporary_switches(
    _: *mut cef_app_t,
    _: *const cef_string_t,
    cmd: *mut cef_command_line_t,
) {
    let mut name: Vec<_> = "use-mock-keychain".encode_utf16().collect();
    let mut store: Vec<_> = "password-store".encode_utf16().collect();
    let mut basic: Vec<_> = "basic".encode_utf16().collect();
    // SAFETY: CEF borrows these buffers for the duration of each call.
    unsafe {
        ((*cmd).append_switch.unwrap())(cmd, &string(&mut name));
        ((*cmd).append_switch_with_value.unwrap())(cmd, &string(&mut store), &string(&mut basic));
    }
}
