#[cfg(target_os = "android")]
use jni::objects::{JClass, JObject, JString, JValue};
#[cfg(target_os = "android")]
use jni::sys::jint;
#[cfg(target_os = "android")]
use jni::{JNIEnv, JavaVM};
#[cfg(target_os = "android")]
use jni22::{EnvUnowned as VerifierEnvUnowned, objects::JObject as VerifierJObject};
#[cfg(target_os = "android")]
use ndk_context::android_context;
#[cfg(target_os = "android")]
use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
};
use serde::Serialize;
#[cfg(target_os = "android")]
use std::ffi::c_void;
#[cfg(target_os = "android")]
use std::fs;
#[cfg(target_os = "android")]
use std::path::PathBuf;
#[cfg(target_os = "android")]
use std::ptr::NonNull;
#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "android")]
use std::sync::{Arc, Mutex};
#[cfg(target_os = "android")]
static INIT_NDK_CONTEXT: std::sync::Once = std::sync::Once::new();
#[cfg(target_os = "android")]
static INIT_RUSTLS_PLATFORM_VERIFIER: std::sync::Once = std::sync::Once::new();
#[cfg(target_os = "android")]
static SURFACE_READY: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "android")]
pub struct AndroidSurfaceWindow {
    ptr: NonNull<ndk_sys::ANativeWindow>,
}

#[cfg(target_os = "android")]
unsafe impl Send for AndroidSurfaceWindow {}
#[cfg(target_os = "android")]
unsafe impl Sync for AndroidSurfaceWindow {}

#[cfg(target_os = "android")]
impl Drop for AndroidSurfaceWindow {
    fn drop(&mut self) {
        unsafe {
            ndk_sys::ANativeWindow_release(self.ptr.as_ptr());
        }
    }
}

#[cfg(target_os = "android")]
impl HasWindowHandle for AndroidSurfaceWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = AndroidNdkWindowHandle::new(self.ptr.cast::<c_void>());
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AndroidNdk(handle)) })
    }
}

#[cfg(target_os = "android")]
impl HasDisplayHandle for AndroidSurfaceWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let handle = AndroidDisplayHandle::new();
        Ok(unsafe { DisplayHandle::borrow_raw(RawDisplayHandle::Android(handle)) })
    }
}

#[cfg(target_os = "android")]
static ANDROID_SURFACE: Mutex<Option<(Arc<AndroidSurfaceWindow>, u32, u32)>> = Mutex::new(None);

#[cfg(target_os = "android")]
pub fn android_surface_ready() -> bool {
    SURFACE_READY.load(Ordering::Acquire)
}

#[cfg(target_os = "android")]
pub fn current_android_surface() -> Option<(Arc<AndroidSurfaceWindow>, u32, u32)> {
    ANDROID_SURFACE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AndroidStorageRoot {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub writable: bool,
}

#[cfg(target_os = "android")]
fn ndk_context_is_initialized() -> bool {
    // tao 0.37+ initializes ndk-context in its Android `onCreate` glue (with the
    // application context) before `main` runs; tao 0.35 (the Android CI pin) does
    // not. `ndk-context` 0.1.x has no `get_or_init`, and `android_context()`
    // panics when the context is unset, so probe with `catch_unwind`. A no-op
    // panic hook is installed for the duration of the probe so the app's real
    // hook doesn't log a scary `PANIC!` line on every startup.
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let initialized = std::panic::catch_unwind(ndk_context::android_context).is_ok();
    std::panic::set_hook(previous_hook);
    initialized
}

#[cfg(target_os = "android")]
pub fn initialize_android(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|webview| {
        webview.jni_handle().exec(|env, context, _webview| {
            if ndk_context_is_initialized() {
                log::info!("ndk-context already initialized by tao; skipping re-init.");
            } else if let Ok(vm) = env.get_java_vm() {
                let vm_ptr = vm.get_java_vm_pointer() as *mut std::ffi::c_void;
                let context_ptr = context.as_raw() as *mut std::ffi::c_void;

                INIT_NDK_CONTEXT.call_once(|| unsafe {
                    ndk_context::initialize_android_context(vm_ptr, context_ptr);
                    log::info!("Successfully initialized ndk-context on Android.");
                });
            }

            INIT_RUSTLS_PLATFORM_VERIFIER.call_once(|| {
                let raw_env = env.get_raw() as *mut jni22::sys::JNIEnv;
                let raw_context = context.as_raw() as jni22::sys::jobject;

                let mut env_unowned = unsafe { VerifierEnvUnowned::from_raw(raw_env) };

                match env_unowned
                    .with_env(|env_22| {
                        let verifier_context =
                            unsafe { VerifierJObject::from_raw(env_22, raw_context) };
                        rustls_platform_verifier::android::init_with_env(env_22, verifier_context)
                    })
                    .into_outcome()
                {
                    jni22::Outcome::Ok(()) => {
                        log::info!("Successfully initialized rustls-platform-verifier on Android.");
                    }
                    jni22::Outcome::Err(error) => {
                        log::error!(
                            "Failed to initialize rustls-platform-verifier on Android: {}",
                            error
                        );
                    }
                    jni22::Outcome::Panic(_) => {
                        log::error!(
                            "Panic while initializing rustls-platform-verifier on Android."
                        );
                    }
                }
            });
        });
    });
}

pub fn is_android_content_uri(path: &str) -> bool {
    path.starts_with("content://")
}

#[cfg(target_os = "android")]
pub fn clear_pending_android_exception(env: &mut JNIEnv<'_>) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
}

#[cfg(target_os = "android")]
pub fn map_android_jni_error(env: &mut JNIEnv<'_>, err: jni::errors::Error) -> String {
    clear_pending_android_exception(env);
    format!("Android JNI error: {}", err)
}

#[cfg(target_os = "android")]
pub fn close_android_closeable(env: &mut JNIEnv<'_>, closeable: &JObject<'_>) {
    if closeable.is_null() {
        return;
    }

    if let Err(err) = env.call_method(closeable, "close", "()V", &[]) {
        clear_pending_android_exception(env);
        log::warn!("Failed to close Android Closeable: {}", err);
    }
}

#[cfg(target_os = "android")]
pub fn get_android_cached_lut_path(uri: &str, extension: &str) -> anyhow::Result<PathBuf> {
    let vm = unsafe { jni::JavaVM::from_raw(ndk_context::android_context().vm().cast()) }
        .map_err(|e| anyhow::anyhow!("Failed to access Android JVM: {}", e))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| anyhow::anyhow!("Failed to attach current thread: {}", e))?;

    let context = env
        .new_local_ref(unsafe {
            jni::objects::JObject::from_raw(ndk_context::android_context().context().cast())
        })
        .map_err(|e| anyhow::anyhow!(map_android_jni_error(&mut env, e)))?;

    let dirs_array_obj = env
        .call_method(&context, "getExternalMediaDirs", "()[Ljava/io/File;", &[])
        .and_then(|v| v.l())
        .map_err(|e| anyhow::anyhow!(map_android_jni_error(&mut env, e)))?;

    if dirs_array_obj.is_null() {
        return Err(anyhow::anyhow!("External media storage not available"));
    }

    let dirs_array: jni::objects::JObjectArray = dirs_array_obj.into();
    let dir_file = env
        .get_object_array_element(&dirs_array, 0)
        .map_err(|e| anyhow::anyhow!(map_android_jni_error(&mut env, e)))?;

    let path_jstring = env
        .call_method(&dir_file, "getAbsolutePath", "()Ljava/lang/String;", &[])
        .and_then(|v| v.l())
        .map_err(|e| anyhow::anyhow!(map_android_jni_error(&mut env, e)))?;

    let root_path_str: String = env
        .get_string(&path_jstring.into())
        .map_err(|e| anyhow::anyhow!(map_android_jni_error(&mut env, e)))?
        .into();

    let hash = blake3::hash(uri.as_bytes());

    let mut path = PathBuf::from(root_path_str);
    path.push(".lut_cache");

    if !path.exists() {
        fs::create_dir_all(&path)?;
    }

    path.push(format!("{}.{}", &hash.to_hex()[..16], extension));
    Ok(path)
}

#[cfg(target_os = "android")]
pub fn get_android_content_resolver<'local>(
    env: &mut JNIEnv<'local>,
) -> Result<JObject<'local>, String> {
    let context = env
        .new_local_ref(unsafe { JObject::from_raw(android_context().context().cast()) })
        .map_err(|e| map_android_jni_error(env, e))?;

    let resolver = env
        .call_method(
            &context,
            "getContentResolver",
            "()Landroid/content/ContentResolver;",
            &[],
        )
        .and_then(|value| value.l())
        .map_err(|e| map_android_jni_error(env, e))?;

    if resolver.is_null() {
        return Err("Android ContentResolver was null.".into());
    }

    Ok(resolver)
}

#[cfg(target_os = "android")]
pub fn parse_android_uri<'local>(
    env: &mut JNIEnv<'local>,
    uri_str: &str,
) -> Result<JObject<'local>, String> {
    let uri_string = env
        .new_string(uri_str)
        .map_err(|e| map_android_jni_error(env, e))?;

    let uri = env
        .call_static_method(
            "android/net/Uri",
            "parse",
            "(Ljava/lang/String;)Landroid/net/Uri;",
            &[(&uri_string).into()],
        )
        .and_then(|value| value.l())
        .map_err(|e| map_android_jni_error(env, e))?;

    if uri.is_null() {
        return Err(format!("Failed to parse Android content URI: {}", uri_str));
    }

    Ok(uri)
}

#[tauri::command]
pub fn resolve_android_content_uri_name(uri_str: &str) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        let vm = unsafe { JavaVM::from_raw(android_context().vm().cast()) }
            .map_err(|e| format!("Failed to access Android JVM: {}", e))?;
        let mut env = vm
            .attach_current_thread()
            .map_err(|e| format!("Failed to attach current thread to Android JVM: {}", e))?;

        let resolver = get_android_content_resolver(&mut env)?;
        let uri = parse_android_uri(&mut env, uri_str)?;
        let null_obj = JObject::null();

        let cursor = env
            .call_method(
                &resolver,
                "query",
                "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
                &[
                    (&uri).into(),
                    (&null_obj).into(),
                    (&null_obj).into(),
                    (&null_obj).into(),
                    (&null_obj).into(),
                ],
            )
            .and_then(|value| value.l())
            .map_err(|e| map_android_jni_error(&mut env, e))?;

        if cursor.is_null() {
            return Err(format!(
                "ContentResolver query returned no cursor for URI: {}",
                uri_str
            ));
        }

        let result = (|| -> Result<String, String> {
            let moved = env
                .call_method(&cursor, "moveToFirst", "()Z", &[])
                .and_then(|value| value.z())
                .map_err(|e| map_android_jni_error(&mut env, e))?;

            if !moved {
                return Err(format!(
                    "No metadata rows found for content URI: {}",
                    uri_str
                ));
            }

            let display_name_column = env
                .get_static_field(
                    "android/provider/OpenableColumns",
                    "DISPLAY_NAME",
                    "Ljava/lang/String;",
                )
                .and_then(|value| value.l())
                .map_err(|e| map_android_jni_error(&mut env, e))?;
            let column_index = env
                .call_method(
                    &cursor,
                    "getColumnIndex",
                    "(Ljava/lang/String;)I",
                    &[(&display_name_column).into()],
                )
                .and_then(|value| value.i())
                .map_err(|e| map_android_jni_error(&mut env, e))?;

            if column_index < 0 {
                return Err(format!(
                    "DISPLAY_NAME column was unavailable for content URI: {}",
                    uri_str
                ));
            }

            let display_name_obj = env
                .call_method(
                    &cursor,
                    "getString",
                    "(I)Ljava/lang/String;",
                    &[JValue::from(column_index)],
                )
                .and_then(|value| value.l())
                .map_err(|e| map_android_jni_error(&mut env, e))?;

            if display_name_obj.is_null() {
                return Err(format!(
                    "Display name was null for content URI: {}",
                    uri_str
                ));
            }

            let display_name_java = JString::from(display_name_obj);
            let display_name = env
                .get_string(&display_name_java)
                .map_err(|e| map_android_jni_error(&mut env, e))?;

            Ok(display_name.into())
        })();

        close_android_closeable(&mut env, &cursor);
        result
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(uri_str.to_string())
    }
}

#[cfg(target_os = "android")]
pub fn read_android_content_uri(uri_str: &str) -> Result<Vec<u8>, String> {
    let vm = unsafe { JavaVM::from_raw(android_context().vm().cast()) }
        .map_err(|e| format!("Failed to access Android JVM: {}", e))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("Failed to attach current thread to Android JVM: {}", e))?;

    let resolver = get_android_content_resolver(&mut env)?;
    let parsed_uri = parse_android_uri(&mut env, uri_str)?;
    let uri = match env
        .call_static_method(
            "android/provider/MediaStore",
            "setRequireOriginal",
            "(Landroid/net/Uri;)Landroid/net/Uri;",
            &[(&parsed_uri).into()],
        )
        .and_then(|v| v.l())
    {
        Ok(original_uri) if !original_uri.is_null() => original_uri,
        Ok(_) => parsed_uri,
        Err(_) => {
            clear_pending_android_exception(&mut env);
            parsed_uri
        }
    };
    let input_stream = env
        .call_method(
            &resolver,
            "openInputStream",
            "(Landroid/net/Uri;)Ljava/io/InputStream;",
            &[(&uri).into()],
        )
        .and_then(|value| value.l())
        .map_err(|e| map_android_jni_error(&mut env, e))?;

    if input_stream.is_null() {
        return Err(format!(
            "Failed to open InputStream for Android content URI: {}",
            uri_str
        ));
    }

    let result = (|| -> Result<Vec<u8>, String> {
        const BUFFER_SIZE: i32 = 8192;

        let java_buffer = env
            .new_byte_array(BUFFER_SIZE)
            .map_err(|e| map_android_jni_error(&mut env, e))?;
        let mut rust_buffer = vec![0i8; BUFFER_SIZE as usize];
        let mut bytes = Vec::new();

        loop {
            let read_count = env
                .call_method(&input_stream, "read", "([B)I", &[(&java_buffer).into()])
                .and_then(|value| value.i())
                .map_err(|e| map_android_jni_error(&mut env, e))?;

            if read_count < 0 {
                break;
            }

            if read_count == 0 {
                continue;
            }

            let read_len = read_count as usize;
            env.get_byte_array_region(&java_buffer, 0, &mut rust_buffer[..read_len])
                .map_err(|e| map_android_jni_error(&mut env, e))?;
            bytes.extend(rust_buffer[..read_len].iter().map(|byte| *byte as u8));
        }

        Ok(bytes)
    })();

    close_android_closeable(&mut env, &input_stream);
    result
}

#[cfg(target_os = "android")]
pub fn put_android_content_value_string<'local>(
    env: &mut JNIEnv<'local>,
    content_values: &JObject<'local>,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let key_java = env
        .new_string(key)
        .map_err(|e| map_android_jni_error(env, e))?;
    let value_java = env
        .new_string(value)
        .map_err(|e| map_android_jni_error(env, e))?;

    env.call_method(
        content_values,
        "put",
        "(Ljava/lang/String;Ljava/lang/String;)V",
        &[(&key_java).into(), (&value_java).into()],
    )
    .map_err(|e| map_android_jni_error(env, e))?;

    Ok(())
}

#[cfg(target_os = "android")]
pub fn put_android_content_value_int<'local>(
    env: &mut JNIEnv<'local>,
    content_values: &JObject<'local>,
    key: &str,
    value: i32,
) -> Result<(), String> {
    let key_java = env
        .new_string(key)
        .map_err(|e| map_android_jni_error(env, e))?;
    let value_java = env
        .new_object("java/lang/Integer", "(I)V", &[JValue::from(value)])
        .map_err(|e| map_android_jni_error(env, e))?;

    env.call_method(
        content_values,
        "put",
        "(Ljava/lang/String;Ljava/lang/Integer;)V",
        &[(&key_java).into(), (&value_java).into()],
    )
    .map_err(|e| map_android_jni_error(env, e))?;

    Ok(())
}

#[cfg(target_os = "android")]
pub fn delete_android_media_store_item(
    env: &mut JNIEnv<'_>,
    resolver: &JObject<'_>,
    item_uri: &JObject<'_>,
) {
    let null_string = JObject::null();
    let null_args = JObject::null();
    if let Err(err) = env.call_method(
        resolver,
        "delete",
        "(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I",
        &[item_uri.into(), (&null_string).into(), (&null_args).into()],
    ) {
        clear_pending_android_exception(env);
        log::warn!(
            "Failed to delete Android MediaStore item after write error: {}",
            err
        );
    }
}

#[cfg(target_os = "android")]
pub fn save_bytes_to_android_media_store(
    file_name: &str,
    mime_type: &str,
    relative_path: &str,
    collection_class: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let vm = unsafe { JavaVM::from_raw(android_context().vm().cast()) }
        .map_err(|e| format!("Failed to access Android JVM: {}", e))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("Failed to attach current thread to Android JVM: {}", e))?;
    let resolver = get_android_content_resolver(&mut env)?;
    let content_values = env
        .new_object("android/content/ContentValues", "()V", &[])
        .map_err(|e| map_android_jni_error(&mut env, e))?;

    put_android_content_value_string(&mut env, &content_values, "_display_name", file_name)?;
    put_android_content_value_string(&mut env, &content_values, "mime_type", mime_type)?;
    put_android_content_value_string(&mut env, &content_values, "relative_path", relative_path)?;
    put_android_content_value_int(&mut env, &content_values, "is_pending", 1)?;

    let collection_uri = env
        .get_static_field(
            collection_class,
            "EXTERNAL_CONTENT_URI",
            "Landroid/net/Uri;",
        )
        .and_then(|value| value.l())
        .map_err(|e| map_android_jni_error(&mut env, e))?;
    let item_uri = env
        .call_method(
            &resolver,
            "insert",
            "(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;",
            &[(&collection_uri).into(), (&content_values).into()],
        )
        .and_then(|value| value.l())
        .map_err(|e| map_android_jni_error(&mut env, e))?;

    if item_uri.is_null() {
        return Err(format!(
            "Failed to create Android MediaStore item for {}",
            file_name
        ));
    }

    let output_stream = env
        .call_method(
            &resolver,
            "openOutputStream",
            "(Landroid/net/Uri;)Ljava/io/OutputStream;",
            &[(&item_uri).into()],
        )
        .and_then(|value| value.l())
        .map_err(|e| map_android_jni_error(&mut env, e))?;

    if output_stream.is_null() {
        delete_android_media_store_item(&mut env, &resolver, &item_uri);
        return Err(format!(
            "Failed to open Android MediaStore output stream for {}",
            file_name
        ));
    }

    let write_result = (|| -> Result<(), String> {
        let byte_array = env
            .byte_array_from_slice(bytes)
            .map_err(|e| map_android_jni_error(&mut env, e))?;
        env.call_method(&output_stream, "write", "([B)V", &[(&byte_array).into()])
            .map_err(|e| map_android_jni_error(&mut env, e))?;
        env.call_method(&output_stream, "flush", "()V", &[])
            .map_err(|e| map_android_jni_error(&mut env, e))?;
        Ok(())
    })();

    close_android_closeable(&mut env, &output_stream);

    if let Err(err) = write_result {
        delete_android_media_store_item(&mut env, &resolver, &item_uri);
        return Err(err);
    }

    let finalized_values = env
        .new_object("android/content/ContentValues", "()V", &[])
        .map_err(|e| map_android_jni_error(&mut env, e))?;
    put_android_content_value_int(&mut env, &finalized_values, "is_pending", 0)?;

    let null_string = JObject::null();
    let null_args = JObject::null();
    env.call_method(
        &resolver,
        "update",
        "(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I",
        &[
            (&item_uri).into(),
            (&finalized_values).into(),
            (&null_string).into(),
            (&null_args).into(),
        ],
    )
    .map_err(|e| map_android_jni_error(&mut env, e))?;

    Ok(())
}

#[cfg(target_os = "android")]
pub fn save_image_bytes_to_android_gallery(
    file_name: &str,
    mime_type: &str,
    bytes: &[u8],
) -> Result<(), String> {
    save_bytes_to_android_media_store(
        file_name,
        mime_type,
        "Pictures/RapidRaw",
        "android/provider/MediaStore$Images$Media",
        bytes,
    )
}

#[cfg(target_os = "android")]
pub fn save_file_bytes_to_android_downloads(
    file_name: &str,
    mime_type: &str,
    bytes: &[u8],
) -> Result<(), String> {
    save_bytes_to_android_media_store(
        file_name,
        mime_type,
        "Download/RapidRaw",
        "android/provider/MediaStore$Downloads",
        bytes,
    )
}

#[cfg(target_os = "android")]
pub fn get_android_internal_library_root() -> Result<PathBuf, String> {
    let vm = unsafe { JavaVM::from_raw(android_context().vm().cast()) }
        .map_err(|e| format!("Failed to access Android JVM: {}", e))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("Failed to attach current thread: {}", e))?;

    let context = env
        .new_local_ref(unsafe { JObject::from_raw(android_context().context().cast()) })
        .map_err(|e| map_android_jni_error(&mut env, e))?;

    let dirs_array_obj = env
        .call_method(&context, "getExternalMediaDirs", "()[Ljava/io/File;", &[])
        .and_then(|v| v.l())
        .map_err(|e| map_android_jni_error(&mut env, e))?;

    if dirs_array_obj.is_null() {
        return Err("External media storage not available".to_string());
    }

    let dirs_array: jni::objects::JObjectArray = dirs_array_obj.into();

    let dir_file = env
        .get_object_array_element(&dirs_array, 0)
        .map_err(|e| map_android_jni_error(&mut env, e))?;

    if dir_file.is_null() {
        return Err("Primary external media storage is null".to_string());
    }

    let path_jstring = env
        .call_method(&dir_file, "getAbsolutePath", "()Ljava/lang/String;", &[])
        .and_then(|v| v.l())
        .map_err(|e| map_android_jni_error(&mut env, e))?;

    let path: String = env
        .get_string(&path_jstring.into())
        .map_err(|e| map_android_jni_error(&mut env, e))?
        .into();

    let media_path = PathBuf::from(path);
    let library_dir = media_path.join(".library");

    if !library_dir.exists() {
        fs::create_dir_all(&library_dir).map_err(|e| e.to_string())?;
    }
    Ok(library_dir)
}

#[cfg(target_os = "android")]
pub fn get_android_native_lib_dir() -> Option<PathBuf> {
    let vm = unsafe { JavaVM::from_raw(android_context().vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let context = env
        .new_local_ref(unsafe { JObject::from_raw(android_context().context().cast()) })
        .ok()?;
    let app_info = env
        .call_method(
            &context,
            "getApplicationInfo",
            "()Landroid/content/pm/ApplicationInfo;",
            &[],
        )
        .and_then(|v| v.l())
        .ok()?;
    if app_info.is_null() {
        return None;
    }
    let dir_obj = env
        .get_field(&app_info, "nativeLibraryDir", "Ljava/lang/String;")
        .and_then(|v| v.l())
        .ok()?;
    if dir_obj.is_null() {
        return None;
    }
    let dir_str: String = env.get_string(&JString::from(dir_obj)).ok()?.into();
    if dir_str.is_empty() {
        None
    } else {
        Some(PathBuf::from(dir_str))
    }
}

#[cfg(target_os = "android")]
pub fn notify_android_media_scanner(path: &str) {
    let Ok(vm) = (unsafe { JavaVM::from_raw(android_context().vm().cast()) }) else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let Ok(context) =
        env.new_local_ref(unsafe { JObject::from_raw(android_context().context().cast()) })
    else {
        return;
    };
    let Ok(path_jstr) = env.new_string(path) else {
        return;
    };
    let Ok(string_class) = env.find_class("java/lang/String") else {
        clear_pending_android_exception(&mut env);
        return;
    };
    let Ok(paths_arr) = env.new_object_array(1, string_class, &path_jstr) else {
        clear_pending_android_exception(&mut env);
        return;
    };
    let null_obj = JObject::null();
    if env
        .call_static_method(
            "android/media/MediaScannerConnection",
            "scanFile",
            "(Landroid/content/Context;[Ljava/lang/String;[Ljava/lang/String;Landroid/media/MediaScannerConnection$OnScanCompletedListener;)V",
            &[
                (&context).into(),
                (&paths_arr).into(),
                (&null_obj).into(),
                (&null_obj).into(),
            ],
        )
        .is_err()
    {
        clear_pending_android_exception(&mut env);
    }
}

#[cfg(target_os = "android")]
pub fn perform_android_haptic(kind: crate::platform::haptics::HapticKind) {
    let Ok(vm) = (unsafe { JavaVM::from_raw(android_context().vm().cast()) }) else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let Ok(context) =
        env.new_local_ref(unsafe { JObject::from_raw(android_context().context().cast()) })
    else {
        return;
    };
    let Ok(service_name) = env.new_string("vibrator_manager") else {
        return;
    };
    let manager = match env
        .call_method(
            &context,
            "getSystemService",
            "(Ljava/lang/String;)Ljava/lang/Object;",
            &[(&service_name).into()],
        )
        .and_then(|v| v.l())
    {
        Ok(m) if !m.is_null() => m,
        _ => {
            clear_pending_android_exception(&mut env);
            return;
        }
    };
    let vibrator = match env
        .call_method(&manager, "getDefaultVibrator", "()Landroid/os/Vibrator;", &[])
        .and_then(|v| v.l())
    {
        Ok(v) if !v.is_null() => v,
        _ => {
            clear_pending_android_exception(&mut env);
            return;
        }
    };
    // EFFECT_TICK = 2, EFFECT_CLICK = 0
    let effect_id: jint = match kind {
        crate::platform::haptics::HapticKind::Alignment => 2,
        crate::platform::haptics::HapticKind::Level => 0,
    };
    let effect = match env
        .call_static_method(
            "android/os/VibrationEffect",
            "createPredefined",
            "(I)Landroid/os/VibrationEffect;",
            &[JValue::from(effect_id)],
        )
        .and_then(|v| v.l())
    {
        Ok(e) if !e.is_null() => e,
        _ => {
            clear_pending_android_exception(&mut env);
            return;
        }
    };
    if env
        .call_method(
            &vibrator,
            "vibrate",
            "(Landroid/os/VibrationEffect;)V",
            &[(&effect).into()],
        )
        .is_err()
    {
        clear_pending_android_exception(&mut env);
    }
}

#[tauri::command]
pub fn list_android_storage_roots() -> Result<Vec<AndroidStorageRoot>, String> {
    #[cfg(target_os = "android")]
    {
        let mut roots = Vec::new();
        let primary = std::path::Path::new("/storage/emulated/0");
        if primary.is_dir() {
            let candidates = [
                ("Internal Storage", primary, "internal"),
                ("Camera (DCIM)", &primary.join("DCIM"), "media"),
                ("Pictures", &primary.join("Pictures"), "media"),
                ("Downloads", &primary.join("Download"), "media"),
                ("Documents", &primary.join("Documents"), "media"),
            ];
            for (name, path, kind) in candidates {
                if path.is_dir() && std::fs::read_dir(path).is_ok() {
                    roots.push(AndroidStorageRoot {
                        name: name.to_string(),
                        path: path.to_string_lossy().into_owned(),
                        kind: kind.to_string(),
                        writable: true,
                    });
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir("/storage") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name == "emulated" || name == "self" || name.starts_with('.') {
                    continue;
                }
                let path = entry.path();
                if path.is_dir() && std::fs::read_dir(&path).is_ok() {
                    roots.push(AndroidStorageRoot {
                        name: format!("External ({})", name),
                        path: path.to_string_lossy().into_owned(),
                        kind: "external".to_string(),
                        writable: true,
                    });
                }
            }
        }
        if let Ok(lib_root) = get_android_internal_library_root() {
            roots.push(AndroidStorageRoot {
                name: "App Library".to_string(),
                path: lib_root.to_string_lossy().into_owned(),
                kind: "app".to_string(),
                writable: true,
            });
        }
        Ok(roots)
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(Vec::new())
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_CyberTimon_RapidRAW_MainActivity_nativeOnSurfaceCreated(
    mut env: JNIEnv,
    _class: JClass,
    surface: JObject,
    width: jint,
    height: jint,
) {
    if surface.is_null() {
        return;
    }
    let raw_win = unsafe {
        ndk_sys::ANativeWindow_fromSurface(env.get_raw().cast(), surface.as_raw().cast())
    };
    let Some(ptr) = NonNull::new(raw_win) else {
        log::error!("ANativeWindow_fromSurface returned null");
        return;
    };
    let w = width.max(1) as u32;
    let h = height.max(1) as u32;
    let window = Arc::new(AndroidSurfaceWindow { ptr });
    {
        let mut guard = ANDROID_SURFACE.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some((window.clone(), w, h));
    }
    SURFACE_READY.store(true, Ordering::Release);
    crate::render::gpu::display::attach_android_surface(window, w, h);
    let _ = &mut env;
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_CyberTimon_RapidRAW_MainActivity_nativeOnSurfaceChanged(
    _env: JNIEnv,
    _class: JClass,
    width: jint,
    height: jint,
) {
    let w = width.max(1) as u32;
    let h = height.max(1) as u32;
    {
        let mut guard = ANDROID_SURFACE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, ref mut gw, ref mut gh)) = *guard {
            *gw = w;
            *gh = h;
        }
    }
    crate::render::gpu::display::resize_android_surface(w, h);
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_CyberTimon_RapidRAW_MainActivity_nativeOnSurfaceDestroyed(
    _env: JNIEnv,
    _class: JClass,
) {
    SURFACE_READY.store(false, Ordering::Release);
    {
        let mut guard = ANDROID_SURFACE.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }
    crate::render::gpu::display::detach_android_surface();
}

