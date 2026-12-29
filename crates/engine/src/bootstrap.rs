//! Process entry points: the browser process and the helper (renderer, GPU,
//! utility) processes.

use std::sync::Arc;

use cef::args::Args;
use cef::*;

use crate::cef_app::{BrowserApp, HelperApp};
use crate::config::EngineConfig;
use crate::engine::{Engine, EngineDelegate};

/// Windows: the sandbox information CEF's `bootstrap.exe` made for this
/// process; null everywhere else.
static SANDBOX_INFO: std::sync::atomic::AtomicPtr<u8> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

/// Windows: hand over the sandbox information of CEF's bootstrap, before
/// [`run`] or [`run_helper`]. Without it Chromium's sandboxed processes
/// (the GPU process first) do not start.
#[cfg(target_os = "windows")]
pub fn set_sandbox_info(info: *mut std::ffi::c_void) {
    SANDBOX_INFO.store(info.cast(), std::sync::atomic::Ordering::SeqCst);
}

/// Whether CEF's bootstrap started this process (Windows packages).
pub fn started_by_bootstrap() -> bool {
    !sandbox_info().is_null()
}

fn sandbox_info() -> *mut u8 {
    SANDBOX_INFO.load(std::sync::atomic::Ordering::SeqCst)
}

/// Make the private `DevTools` pipe (`devpipe.rs`) now. It needs file
/// descriptors 3 and 4, which the next file opened anywhere in the process
/// takes (what the starting program left there is moved aside): call this
/// first in the browser process, before any thread is started. Without it
/// [`run`] tries later, and fails for the whole run if a thread has a file
/// open then.
pub fn reserve_devtools_pipe() {
    crate::devpipe::open();
}

/// macOS: the CEF framework, from [`load_framework`] until [`run`] takes it.
#[cfg(target_os = "macos")]
fn framework() -> std::sync::MutexGuard<'static, Option<library_loader::LibraryLoader>> {
    static FRAMEWORK: std::sync::Mutex<Option<library_loader::LibraryLoader>> =
        std::sync::Mutex::new(None);
    FRAMEWORK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// macOS: load the CEF framework now. While it loads, Chromium's allocator
/// takes the place of the system's for the whole process; a thread that
/// allocates or frees memory at that moment can end the process. Call this
/// in the browser process before starting a thread that works on its own.
/// Without it [`run`] loads the framework. Other systems link CEF directly.
///
/// # Panics
/// Where the framework cannot be loaded: nothing works without it.
pub fn load_framework() {
    #[cfg(target_os = "macos")]
    {
        let mut framework = framework();
        if framework.is_none() {
            let exe = std::env::current_exe().expect("exe path");
            let loader = library_loader::LibraryLoader::new(&exe, false);
            assert!(loader.load(), "failed to load the CEF framework");
            *framework = Some(loader);
        }
    }
}

/// Run the browser process. Blocks until Magnetite quits.
/// Returns the process exit code.
pub fn run(config: EngineConfig, delegate: Arc<dyn EngineDelegate>) -> i32 {
    load_framework();
    // Unloaded when this function returns.
    #[cfg(target_os = "macos")]
    let _loader = framework().take();
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    #[cfg(target_os = "macos")]
    crate::mac::setup_application();

    let args = Args::new();
    let main_args = args.as_main_args();

    // The main executable is only ever the browser process on macOS.
    let code = execute_process(Some(main_args), None::<&mut App>, sandbox_info());
    if code >= 0 {
        return code;
    }
    // The browser process: the installer waits for it to close.
    #[cfg(target_os = "windows")]
    crate::win::mark_running();

    if let Err(e) = std::fs::create_dir_all(&config.data_dir) {
        crate::trace(&format!("cannot create {}: {e}", config.data_dir.display()));
    }
    // Before CEF starts: Chromium picks up the pipe's fds during start-up.
    // Made already where the application asked first (`reserve_devtools_pipe`).
    if !crate::devpipe::open() {
        crate::trace("no DevTools pipe: extension buttons stay without a popup");
    }
    let root_cache = config.cef_root();
    let default_cache = config.default_profile_dir();
    let helper = config
        .helper
        .as_ref()
        .map(|p| CefString::from(p.to_string_lossy().as_ref()))
        .unwrap_or_default();
    let accept_languages = CefString::from(config.accept_languages.as_str());
    Engine::init(config, delegate);

    let mut app = BrowserApp::new();
    let settings = Settings {
        browser_subprocess_path: helper,
        no_sandbox: i32::from(!cfg!(feature = "sandbox")),
        root_cache_path: CefString::from(root_cache.to_string_lossy().as_ref()),
        cache_path: CefString::from(default_cache.to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        accept_language_list: accept_languages,
        // Chromium's own texts (dialogs, prompts) in the language of ours
        // (`magnetite_ui::set_language`). Linux: CEF goes by the system's.
        locale: CefString::from(magnetite_ui::language()),
        // Development builds only: Chrome DevTools Protocol on localhost, so
        // tests can drive pages without synthetic input. Any local program
        // could drive it, so release builds ignore the variable.
        remote_debugging_port: std::env::var("MAGNETITE_DEVTOOLS_PORT")
            .ok()
            .filter(|_| cfg!(debug_assertions))
            .and_then(|p| p.parse().ok())
            .unwrap_or(0),
        ..Default::default()
    };
    // 0 by design when another Magnetite already runs on this data folder,
    // and when CEF cannot start: leave with CEF's exit code, calling nothing
    // else of CEF.
    if initialize(
        Some(main_args),
        Some(&settings),
        Some(&mut app),
        sandbox_info(),
    ) != 1
    {
        return get_exit_code();
    }

    #[cfg(target_os = "macos")]
    let _app_delegate = crate::mac::setup_app_delegate();

    run_message_loop();
    #[cfg(target_os = "linux")]
    crate::clipboard::hand_over();
    shutdown();
    0
}

/// Entry point of the helper executable.
pub fn run_helper() -> i32 {
    let args = Args::new();

    #[cfg(all(target_os = "macos", feature = "sandbox"))]
    let _sandbox = {
        let mut sandbox = cef::sandbox::Sandbox::new();
        sandbox.initialize(args.as_main_args());
        sandbox
    };

    #[cfg(target_os = "macos")]
    let _loader = {
        let loader =
            library_loader::LibraryLoader::new(&std::env::current_exe().expect("exe path"), true);
        assert!(loader.load(), "failed to load the CEF framework");
        loader
    };
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let mut app = HelperApp::create();
    execute_process(Some(args.as_main_args()), Some(&mut app), sandbox_info())
}
