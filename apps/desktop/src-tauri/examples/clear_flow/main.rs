//! 仅用隔离桌面进程、编译好的前端和测试版内存凭据。生产 crate 不挂载此入口。
#![allow(dead_code, unused_imports)]
#[cfg(test)]
include!("../../src/lib.rs");

#[cfg(test)]
mod probe;

#[cfg(test)]
fn main() {
    probe::run();
}

#[cfg(not(test))]
fn main() {
    panic!("仅供清空专项使用");
}
