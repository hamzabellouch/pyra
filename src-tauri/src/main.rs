#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Avoid blank/flickering transparent WebKitGTK surfaces on VMs and certain Linux GPUs.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    pyra_lib::run()
}
