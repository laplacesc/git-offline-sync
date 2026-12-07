//! “在终端中打开”：终端选择、检测与启动参数。所有启动都用参数数组，不经过 shell。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::error::{invalid, Result, SyncError};

/// 设置中选择的终端；缺省为系统默认。
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Terminal {
    #[default]
    System,
    Preset {
        id: String,
    },
    /// 自定义程序；`args` 中的 `{dir}` 替换为目标目录。
    Custom {
        path: String,
        args: Vec<String>,
    },
}

impl Terminal {
    pub fn is_system(&self) -> bool {
        *self == Terminal::System
    }
}

/// 当前平台支持的预设。
#[derive(Debug, Clone, Copy)]
struct PresetDef {
    id: &'static str,
    name: &'static str,
    /// macOS：`.app` 包名；Windows：可执行文件名。
    bundle: &'static str,
}

#[cfg(target_os = "macos")]
const PRESETS: &[PresetDef] = &[
    PresetDef {
        id: "terminal",
        name: "Terminal",
        bundle: "Terminal.app",
    },
    PresetDef {
        id: "iterm2",
        name: "iTerm2",
        bundle: "iTerm.app",
    },
    PresetDef {
        id: "ghostty",
        name: "Ghostty",
        bundle: "Ghostty.app",
    },
    PresetDef {
        id: "warp",
        name: "Warp",
        bundle: "Warp.app",
    },
    PresetDef {
        id: "wezterm",
        name: "WezTerm",
        bundle: "WezTerm.app",
    },
    PresetDef {
        id: "otty",
        name: "Otty",
        bundle: "Otty.app",
    },
    PresetDef {
        id: "tern",
        name: "Tern",
        bundle: "Tern.app",
    },
];

#[cfg(windows)]
const PRESETS: &[PresetDef] = &[
    PresetDef {
        id: "windows-terminal",
        name: "Windows Terminal",
        bundle: "wt.exe",
    },
    PresetDef {
        id: "powershell",
        name: "PowerShell",
        bundle: "pwsh.exe",
    },
    PresetDef {
        id: "cmd",
        name: "命令提示符",
        bundle: "cmd.exe",
    },
];

#[cfg(not(any(target_os = "macos", windows)))]
const PRESETS: &[PresetDef] = &[];

#[derive(Debug, Clone, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TerminalPreset {
    pub id: String,
    pub name: String,
    /// 本机已安装。
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TerminalOptions {
    /// “系统默认”实际使用的终端名称。
    pub system: String,
    pub presets: Vec<TerminalPreset>,
}

/// 预设在本机的位置（`.app` 包或可执行文件）。
fn locate(def: &PresetDef) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let mut dirs = vec![
            PathBuf::from("/Applications"),
            PathBuf::from("/System/Applications/Utilities"),
            PathBuf::from("/Applications/Utilities"),
        ];
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Applications"));
        }
        dirs.into_iter()
            .map(|d| d.join(def.bundle))
            .find(|p| p.is_dir())
    }
    #[cfg(windows)]
    {
        let in_path = |exe: &str| {
            std::env::var_os("PATH").and_then(|p| {
                std::env::split_paths(&p)
                    .map(|d| d.join(exe))
                    .find(|p| p.is_file())
            })
        };
        match def.id {
            "windows-terminal" => in_path("wt.exe").or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .map(|d| PathBuf::from(d).join("Microsoft\\WindowsApps\\wt.exe"))
                    .filter(|p| p.exists())
            }),
            "powershell" => in_path("pwsh.exe").or_else(|| in_path("powershell.exe")),
            _ => in_path(def.bundle).or_else(|| {
                std::env::var_os("SystemRoot")
                    .map(|r| PathBuf::from(r).join("System32").join(def.bundle))
                    .filter(|p| p.is_file())
            }),
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = def;
        None
    }
}

fn find_def(id: &str) -> Option<&'static PresetDef> {
    PRESETS.iter().find(|d| d.id == id)
}

/// 系统默认对应的预设：macOS 为 Terminal；Windows 有 Windows Terminal 时用它，否则命令提示符。
fn system_def() -> Option<&'static PresetDef> {
    if cfg!(windows) {
        find_def("windows-terminal")
            .filter(|d| locate(d).is_some())
            .or_else(|| find_def("cmd"))
    } else {
        PRESETS.first()
    }
}

pub fn options() -> TerminalOptions {
    TerminalOptions {
        system: system_def().map_or("系统终端", |d| d.name).to_string(),
        presets: PRESETS
            .iter()
            .map(|d| TerminalPreset {
                id: d.id.into(),
                name: d.name.into(),
                available: locate(d).is_some(),
            })
            .collect(),
    }
}

/// 保存配置时的校验：预设属于当前平台，自定义程序是存在的绝对路径。
pub fn validate(t: &Terminal) -> Result<()> {
    match t {
        Terminal::System => Ok(()),
        Terminal::Preset { id } if find_def(id).is_some() => Ok(()),
        Terminal::Preset { id } => invalid(format!("当前系统不支持终端预设 {id}")),
        Terminal::Custom { path, .. } => {
            let p = Path::new(path.trim());
            if path.trim().is_empty() {
                invalid("请填写自定义终端程序的路径")
            } else if !p.is_absolute() {
                invalid("自定义终端程序必须是绝对路径")
            } else if !p.exists() {
                invalid(format!("自定义终端程序不存在：{}", p.display()))
            } else {
                Ok(())
            }
        }
    }
}

/// 一次启动：程序、参数，以及是否等待它退出（`open` 会立即返回并报告错误）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub wait: bool,
    /// Windows：为控制台程序新建窗口。
    pub new_console: bool,
    /// 优先尝试：在已打开的终端窗口中新建标签页（程序与参数）；失败时退回 `program`。
    pub tab: Option<(PathBuf, Vec<OsString>)>,
}

fn os(s: impl Into<OsString>) -> OsString {
    s.into()
}

/// 预设的启动参数；`found` 为检测到的位置。
fn preset_launch(def: &PresetDef, found: &Path, dir: &Path) -> Launch {
    let mut l = Launch {
        name: def.name.into(),
        program: PathBuf::from("/usr/bin/open"),
        args: vec![os("-a"), found.into(), dir.into()],
        wait: true,
        new_console: false,
        tab: None,
    };
    match def.id {
        // Tern CLI：`tern DIR` 在 DIR 打开新标签页。
        "tern" => {
            l.program = found.join("Contents/MacOS/tern");
            l.args = vec![dir.into()];
            l.wait = false;
            l.tab = Some((
                l.program.clone(),
                vec![os("new"), os("tab"), os("--cwd"), dir.into()],
            ));
        }
        "wezterm" => {
            l.program = found.join("Contents/MacOS/wezterm");
            l.args = vec![os("start"), os("--cwd"), dir.into()];
            l.wait = false;
            l.tab = Some((
                l.program.clone(),
                vec![os("cli"), os("spawn"), os("--cwd"), dir.into()],
            ));
        }
        "windows-terminal" => {
            l.program = found.into();
            l.args = vec![os("-d"), dir.into()];
            l.wait = false;
        }
        "powershell" => {
            l.program = found.into();
            l.args = vec![os("-NoExit")];
            l.wait = false;
            l.new_console = true;
        }
        "cmd" => {
            l.program = found.into();
            l.args = vec![os("/k")];
            l.wait = false;
            l.new_console = true;
        }
        _ => {}
    }
    l
}

fn custom_launch(path: &str, args: &[String], dir: &Path) -> Launch {
    let program = PathBuf::from(path.trim());
    let name = program
        .file_stem()
        .map_or_else(|| path.to_string(), |s| s.to_string_lossy().into_owned());
    let dir_text = dir.to_string_lossy();
    let replaced: Vec<OsString> = args
        .iter()
        .map(|a| os(a.replace("{dir}", &dir_text)))
        .collect();
    // macOS 的 .app 包通过 open 启动。
    if cfg!(target_os = "macos") && program.extension().is_some_and(|e| e == "app") {
        let mut a = vec![os("-a"), program.into()];
        if replaced.is_empty() {
            a.push(dir.into());
        } else {
            a.push(os("--args"));
            a.extend(replaced);
        }
        return Launch {
            name,
            program: PathBuf::from("/usr/bin/open"),
            args: a,
            wait: true,
            new_console: false,
            tab: None,
        };
    }
    Launch {
        name,
        program,
        args: replaced,
        wait: false,
        new_console: cfg!(windows),
        tab: None,
    }
}

/// 根据设置计算启动参数；预设未安装时报错，不换用其他终端。
pub fn launch_for(t: &Terminal, dir: &Path) -> Result<Launch> {
    match t {
        Terminal::System => {
            let Some(def) = system_def() else {
                return Ok(Launch {
                    name: "x-terminal-emulator".into(),
                    program: PathBuf::from("x-terminal-emulator"),
                    args: vec![],
                    wait: false,
                    new_console: false,
                    tab: None,
                });
            };
            let found = locate(def).ok_or_else(|| not_installed(def.name))?;
            Ok(preset_launch(def, &found, dir))
        }
        Terminal::Preset { id } => {
            let def = find_def(id)
                .ok_or_else(|| SyncError::Invalid(format!("当前系统不支持终端预设 {id}")))?;
            let found = locate(def).ok_or_else(|| not_installed(def.name))?;
            Ok(preset_launch(def, &found, dir))
        }
        Terminal::Custom { path, args } => {
            if !Path::new(path.trim()).exists() {
                return invalid(format!(
                    "无法启动终端 {}：程序不存在，请在设置中重新选择",
                    path.trim()
                ));
            }
            Ok(custom_launch(path, args, dir))
        }
    }
}

fn not_installed(name: &str) -> SyncError {
    SyncError::Invalid(format!(
        "无法启动终端 {name}：本机未安装，请在设置中重新选择终端"
    ))
}

/// 运行“新建标签页”命令，最多等 5 秒；成功退出返回 true。终端没在运行或命令不支持时返回 false，由调用方退回新开窗口。
fn try_tab(program: &Path, args: &[OsString], dir: &Path) -> bool {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// 在目录中打开终端。
pub fn open(t: &Terminal, dir: &Path) -> Result<()> {
    let l = launch_for(t, dir)?;
    if let Some((program, args)) = &l.tab {
        if try_tab(program, args, dir) {
            return Ok(());
        }
    }
    let mut cmd = Command::new(&l.program);
    cmd.args(&l.args).current_dir(dir).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NEW_CONSOLE / CREATE_NO_WINDOW
        cmd.creation_flags(if l.new_console {
            0x0000_0010
        } else {
            0x0800_0000
        });
    }
    let fail = |reason: String| SyncError::Invalid(format!("无法启动终端 {}：{reason}", l.name));
    if l.wait {
        let out = cmd
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| fail(e.to_string()))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(fail(if stderr.is_empty() {
                format!("退出码 {}", out.status.code().unwrap_or(-1))
            } else {
                stderr
            }));
        }
        Ok(())
    } else {
        let mut child = cmd
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| fail(e.to_string()))?;
        // 不等待终端退出，但要回收子进程，避免留下僵尸进程。
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_args_replace_dir_placeholder() {
        let dir = Path::new("/work/a b");
        let l = custom_launch(
            "/opt/term/bin/kitty",
            &["--directory".into(), "{dir}".into(), "-x{dir}y".into()],
            dir,
        );
        assert_eq!(l.name, "kitty");
        assert_eq!(l.program, PathBuf::from("/opt/term/bin/kitty"));
        assert_eq!(
            l.args,
            vec![os("--directory"), os("/work/a b"), os("-x/work/a by")]
        );
        assert!(!l.wait);
        // 没有 {dir} 时只依赖工作目录。
        assert!(custom_launch("/opt/t", &[], dir).args.is_empty());
    }

    #[test]
    fn validates_terminal_choice() {
        validate(&Terminal::System).unwrap();
        assert!(validate(&Terminal::Preset { id: "nope".into() }).is_err());
        let rel = Terminal::Custom {
            path: "bin/term".into(),
            args: vec![],
        };
        assert!(validate(&rel).unwrap_err().to_string().contains("绝对路径"));
        let exe = std::env::current_exe().unwrap();
        validate(&Terminal::Custom {
            path: exe.display().to_string(),
            args: vec![],
        })
        .unwrap();
        let missing = Terminal::Custom {
            path: exe.with_file_name("no-such-terminal").display().to_string(),
            args: vec![],
        };
        assert!(validate(&missing)
            .unwrap_err()
            .to_string()
            .contains("不存在"));
        assert!(launch_for(&missing, Path::new("/"))
            .unwrap_err()
            .to_string()
            .contains("无法启动终端"));
        if let Some(def) = PRESETS.first() {
            validate(&Terminal::Preset { id: def.id.into() }).unwrap();
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_presets_build_launch_arguments() {
        let dir = Path::new("/w");
        let app = |b: &str| PathBuf::from("/Applications").join(b);
        let tern = preset_launch(find_def("tern").unwrap(), &app("Tern.app"), dir);
        assert_eq!(tern.program, app("Tern.app/Contents/MacOS/tern"));
        assert_eq!(tern.args, vec![os("/w")]);
        assert_eq!(
            tern.tab,
            Some((
                app("Tern.app/Contents/MacOS/tern"),
                vec![os("new"), os("tab"), os("--cwd"), os("/w")]
            ))
        );
        let iterm = preset_launch(find_def("iterm2").unwrap(), &app("iTerm.app"), dir);
        assert_eq!(iterm.program, PathBuf::from("/usr/bin/open"));
        assert_eq!(
            iterm.args,
            vec![os("-a"), app("iTerm.app").into(), os("/w")]
        );
        assert!(iterm.wait);
        let wez = preset_launch(find_def("wezterm").unwrap(), &app("WezTerm.app"), dir);
        assert_eq!(wez.args, vec![os("start"), os("--cwd"), os("/w")]);
        assert_eq!(
            wez.tab.unwrap().1,
            vec![os("cli"), os("spawn"), os("--cwd"), os("/w")]
        );
        let bundle = custom_launch("/Applications/Foo.app", &["{dir}".into()], dir);
        assert_eq!(
            bundle.args,
            vec![
                os("-a"),
                os("/Applications/Foo.app"),
                os("--args"),
                os("/w")
            ]
        );
        // 系统自带的 Terminal 一定能检测到。
        assert!(options()
            .presets
            .iter()
            .any(|p| p.id == "terminal" && p.available));
        assert_eq!(options().system, "Terminal");
        let not = Terminal::Preset { id: "otty".into() };
        if locate(find_def("otty").unwrap()).is_none() {
            assert!(launch_for(&not, dir)
                .unwrap_err()
                .to_string()
                .contains("Otty"));
        }
    }
}
