use crate::render::gpu::context::GpuContext;
use crate::render::gpu::processor::GpuProcessor;
use std::sync::{Arc, Mutex};

enum CheckError {
    NoAdapter(String),
    Failed(String),
}

fn check(backend: &str) -> Result<String, CheckError> {
    let backends = match backend.to_ascii_lowercase().as_str() {
        "vulkan" => wgpu::Backends::VULKAN,
        "gl" => wgpu::Backends::GL,
        "dx12" => wgpu::Backends::DX12,
        "metal" => wgpu::Backends::METAL,
        other => return Err(CheckError::Failed(format!("Unknown backend '{}'", other))),
    };
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    descriptor.backends = backends;
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| CheckError::NoAdapter(e.to_string()))?;
    let info = adapter.get_info();

    let mut required_features = wgpu::Features::empty();
    if adapter
        .features()
        .contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
    {
        required_features |= wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
    }
    let limits = adapter.limits();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("Shader Check Device"),
        required_features,
        required_limits: limits.clone(),
        experimental_features: wgpu::ExperimentalFeatures::default(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }))
    .map_err(|e| CheckError::Failed(format!("Could not open a {} device: {}", backend, e)))?;

    let errors = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&errors);
    device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
        sink.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(error.to_string());
    }));

    let device = Arc::new(device);
    let context = GpuContext {
        instance,
        adapter,
        device: Arc::clone(&device),
        queue: Arc::new(queue),
        limits,
        backend: info.backend,
        display: Default::default(),
        viewer_display: Default::default(),
        pipelines: Default::default(),
        compute: Default::default(),
        motion_blur: Default::default(),
    };

    GpuProcessor::new(context, 512, 512)
        .map_err(CheckError::Failed)?
        .warm_all_shaders();
    crate::render::gpu::compute::ComputePipelines::new(&device).warm_all(&device);
    let decode_errors = [
        crate::decode::demosaic::warm(&device),
        crate::decode::develop::warm(&device),
        crate::adjustments::capture_sharpening::warm(&device),
        crate::decode::hot_pixels::warm(&device),
    ]
    .into_iter()
    .filter_map(|built| built.err().map(|e| e.to_string()));
    crate::render::gpu::display::warm_display_pipelines(&device);
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });

    let mut errors = errors.lock().unwrap_or_else(|e| e.into_inner());
    errors.extend(decode_errors);
    let adapter_name = format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type);
    if errors.is_empty() {
        Ok(format!(
            "{}: all shaders and pipelines compiled",
            adapter_name
        ))
    } else {
        Err(CheckError::Failed(format!(
            "{}:\n{}",
            adapter_name,
            errors.join("\n\n")
        )))
    }
}

fn default_backend() -> &'static str {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        "metal"
    } else if cfg!(target_os = "windows") {
        "dx12"
    } else {
        "vulkan"
    }
}

#[test]
fn shaders_compile_on_gpu_backends() {
    let requested = std::env::var("RAPIDRAW_SHADER_BACKENDS").ok();
    let backends = requested
        .clone()
        .unwrap_or_else(|| default_backend().to_string());
    let mut failures = Vec::new();
    for backend in backends.split_whitespace() {
        match check(backend) {
            Ok(report) => println!("[{}] {}", backend, report),
            Err(CheckError::NoAdapter(reason)) if requested.is_none() => {
                println!("[{}] skipped, no adapter: {}", backend, reason);
            }
            Err(CheckError::NoAdapter(reason)) => {
                failures.push(format!("[{}] no adapter: {}", backend, reason));
            }
            Err(CheckError::Failed(reason)) => failures.push(format!("[{}] {}", backend, reason)),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn no_wgsl_texture_function_parameters() {
    let shader_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shaders");
    let mut violations = Vec::new();
    let entries = std::fs::read_dir(&shader_dir).expect("Failed to read src/shaders");
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("wgsl") {
            continue;
        }
        let content = std::fs::read_to_string(&path).expect("Failed to read WGSL file");
        let mut in_fn_sig = false;
        let mut sig_start_line = 0usize;
        let mut sig_buf = String::new();
        for (idx, raw_line) in content.lines().enumerate() {
            let line = raw_line.split("//").next().unwrap_or("");
            let trimmed = line.trim();
            if !in_fn_sig && trimmed.starts_with("fn ") {
                in_fn_sig = true;
                sig_start_line = idx + 1;
                sig_buf.clear();
            }
            if in_fn_sig {
                sig_buf.push(' ');
                sig_buf.push_str(trimmed);
                if trimmed.contains('{') || trimmed.contains("->") && trimmed.ends_with('{') {
                    if let (Some(open), Some(close)) = (sig_buf.find('('), sig_buf.find(')'))
                        && close > open
                        && sig_buf[open + 1..close].contains("texture_2d")
                    {
                        violations.push(format!(
                            "{}:{}: {}",
                            path.file_name().unwrap_or_default().to_string_lossy(),
                            sig_start_line,
                            sig_buf.trim()
                        ));
                    }
                    in_fn_sig = false;
                } else if trimmed.contains('{') {
                    in_fn_sig = false;
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "WGSL functions must not take texture_2d parameters (crashes ARM Mali VK driver):\n{}",
        violations.join("\n")
    );
}
