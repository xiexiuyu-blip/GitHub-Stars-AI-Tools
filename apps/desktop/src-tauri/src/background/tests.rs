use super::*;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

#[test]
fn background_tasks_wait_in_fifo_queue() {
    let events = Arc::new(Mutex::new(Vec::<&'static str>::new()));
    let (first_started_tx, first_started_rx) = mpsc::channel();
    let first_events = Arc::clone(&events);
    let second_events = Arc::clone(&events);

    let first = thread::spawn(move || {
        let _guard = acquire_background_task("测试任务一").expect("第一个任务应能启动");
        first_events.lock().expect("记录事件").push("first-start");
        first_started_tx.send(()).expect("通知第二个任务");
        thread::sleep(Duration::from_millis(80));
        first_events.lock().expect("记录事件").push("first-end");
    });

    first_started_rx.recv().expect("第一个任务应已启动");
    let second = thread::spawn(move || {
        let _guard = acquire_background_task("测试任务二").expect("第二个任务应排队等待");
        second_events.lock().expect("记录事件").push("second-start");
    });

    first.join().expect("第一个任务应结束");
    second.join().expect("第二个任务应结束");

    let events = events.lock().expect("读取事件");
    assert_eq!(&*events, &["first-start", "first-end", "second-start"]);
}
