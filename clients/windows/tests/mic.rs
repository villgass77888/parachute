//! The real microphone, for one second. Only with FREEFALL_WINDOWS_MIC=1,
//! which nothing sets by itself: it needs the user's word each time. Nothing
//! is sent or kept; it prints lengths and a level.
#![cfg(windows)]

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use freefall_windows::win::mic::{Heard, Mic};

#[test]
fn one_second_of_the_microphone() {
    if std::env::var("FREEFALL_WINDOWS_MIC").as_deref() != Ok("1") {
        return;
    }
    let (tell, heard) = channel();
    let start = Instant::now();
    let mic = Mic::open(move |h| drop(tell.send(h)));
    match heard.recv_timeout(Duration::from_secs(5)).unwrap() {
        Heard::Open => println!("open after {:?}", start.elapsed()),
        Heard::Failed(why) => panic!("{why}"),
        _ => panic!("closed before it was open"),
    }
    std::thread::sleep(Duration::from_secs(1));
    println!("level {:.2}", mic.level());
    let asked = Instant::now();
    mic.finish();
    let Heard::Finished(recording) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
        panic!("no recording");
    };
    println!(
        "closed after {:?}: {recording:?}, silent: {}",
        asked.elapsed(),
        recording.is_dead()
    );
    assert!(recording.length() >= Duration::from_millis(800), "{recording:?}");
}
