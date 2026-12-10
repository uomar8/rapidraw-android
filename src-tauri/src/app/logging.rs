use std::fs;
use std::io::Write;
use std::panic;
use tauri::Manager;

pub fn setup_logging(app_handle: &tauri::AppHandle) {
    #[cfg(target_os = "android")]
    let log_dir = crate::platform::android_observability::android_log_dir()
        .or_else(|| app_handle.path().app_log_dir().ok());
    #[cfg(not(target_os = "android"))]
    let log_dir = app_handle.path().app_log_dir().ok();

    let Some(log_dir) = log_dir else {
        eprintln!("Failed to get app log directory");
        return;
    };

    if let Err(e) = fs::create_dir_all(&log_dir) {
        eprintln!("Failed to create log directory at {:?}: {}", log_dir, e);
    }

    #[cfg(target_os = "android")]
    let log_file_path = log_dir.join(crate::platform::android_observability::LAST_LOG_NAME);
    #[cfg(not(target_os = "android"))]
    let log_file_path = log_dir.join("app.log");

    #[cfg(target_os = "android")]
    let log_file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .append(true)
        .open(&log_file_path)
        .ok();
    #[cfg(not(target_os = "android"))]
    let log_file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&log_file_path)
        .ok();

    let var = std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string());
    let level: log::LevelFilter = var.parse().unwrap_or(log::LevelFilter::Info);

    let mut dispatch = fern::Dispatch::new()
        .format(|out, message, record| {
            out.finish(format_args!(
                "{} [{}] {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                record.level(),
                message
            ))
        })
        .level(level.max(log::LevelFilter::Warn))
        .filter(move |metadata| {
            !crate::decode::raw_processing::swallow_prefix_log(metadata)
                && metadata.level() <= level
        })
        .chain(fern::Output::call(|record| {
            let _ = writeln!(std::io::stderr(), "{}", record.args());
        }));

    if let Some(file) = log_file {
        dispatch = dispatch.chain(file);
    } else {
        eprintln!(
            "Failed to open log file at {:?}. Logging to console only.",
            log_file_path
        );
    }

    if let Err(e) = dispatch.apply() {
        eprintln!("Failed to apply logger configuration: {}", e);
    }

    panic::set_hook(Box::new(|info| {
        if crate::decode::raw_processing::is_reading_prefix() {
            return;
        }
        let message = if let Some(s) = info.payload().downcast_ref::<&'static str>() {
            s.to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            format!("{:?}", info.payload())
        };
        let location = info.location().map_or_else(
            || "at an unknown location".to_string(),
            |loc| format!("at {}:{}:{}", loc.file(), loc.line(), loc.column()),
        );
        #[cfg(target_os = "android")]
        crate::platform::android_observability::record_panic(&location, message.trim());
        log::error!("PANIC! {} - {}", location, message.trim());
    }));

    log::info!(
        "Logger initialized successfully. Log file at: {:?}",
        log_file_path
    );
}

#[tauri::command]
pub fn get_log_file_path(app_handle: tauri::AppHandle) -> Result<String, String> {
    #[cfg(target_os = "android")]
    if let Some(dir) = crate::platform::android_observability::android_log_dir() {
        return Ok(dir
            .join(crate::platform::android_observability::LAST_LOG_NAME)
            .to_string_lossy()
            .to_string());
    }
    let log_dir = app_handle.path().app_log_dir().map_err(|e| e.to_string())?;
    let log_file_path = log_dir.join("app.log");
    Ok(log_file_path.to_string_lossy().to_string())
}

#[tauri::command]
pub fn frontend_log(level: String, message: String) -> Result<(), String> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Ok(());
    }

    let log_line = |line: &str| match level.to_lowercase().as_str() {
        "error" => log::error!("[frontend] {}", line),
        "warn" => log::warn!("[frontend] {}", line),
        "debug" => log::debug!("[frontend] {}", line),
        "trace" => log::trace!("[frontend] {}", line),
        _ => log::info!("[frontend] {}", line),
    };

    for line in trimmed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        log_line(line);
    }

    Ok(())
}
