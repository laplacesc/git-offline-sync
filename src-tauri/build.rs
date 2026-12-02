use std::env;
use std::path::Path;

fn main() {
    // rfd（对话框插件）从 comctl32 v6 导入 TaskDialogIndirect。Tauri 默认只把
    // 清单写进应用资源，库单元测试可执行文件没有清单，启动时报
    // STATUS_ENTRYPOINT_NOT_FOUND。改由链接器为所有产物嵌入同一份清单。
    let windows_msvc = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let mut attributes = tauri_build::Attributes::new();
    if windows_msvc {
        let manifest =
            Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
    }
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
