// 只编译进测试进程。复用私有生产命令和 Tauri 参数解码，不调用 run 的应用启动流程。
#![allow(dead_code, unused_imports)]
#[cfg(test)]
include!("../../src/lib.rs");

#[cfg(not(test))]
fn main() {
    panic!("请通过 tools/cards/run.sh sync-native 运行原生专项");
}

#[cfg(test)]
#[cfg(target_os = "macos")]
mod lifecycle;
#[cfg(test)]
mod probe;
#[cfg(test)]
mod restore_probe;
#[cfg(test)]
fn main() {
    if let Ok(mode) = std::env::var("FSL_RESTORE_PROBE") {
        restore_probe::run(&mode);
        return;
    }
    probe::start();
}
