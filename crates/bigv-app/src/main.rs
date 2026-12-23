#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bigv_app::app::App;
use nana_ui::{
    ApplicationIdentity, DiagnosticsConfig, HostedRunError, NanaApplication, RuntimeApplication,
    WindowDescriptor, register_application_icon,
};

fn main() -> Result<(), HostedRunError> {
    match nana_app_icon::window_icon_from_png(include_bytes!("../icons/window.png")) {
        Ok(icon) => register_application_icon(icon),
        Err(error) => eprintln!("应用图标无法读取：{error}"),
    }
    // 标识沿用旧版，数据目录因此不变。
    let identity = ApplicationIdentity::new(
        "com.nanabigv.desktop",
        "NaNaBigV",
        env!("CARGO_PKG_VERSION"),
    );
    NanaApplication::builder(identity)
        .diagnostics(DiagnosticsConfig::default())
        .run::<RuntimeApplication<App>>(
            WindowDescriptor::new("NaNaBigV")
                .initial_size(1200.0, 800.0)
                .minimum_size(960.0, 600.0)
                .persist_key("main"),
        )
}
