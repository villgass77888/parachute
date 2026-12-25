//! `--self-test`: the installed program shows on its own that nothing starts
//! before the user's yes, and that a dry run then does nothing but talk. It
//! uses a throwaway folder, no saved key, and stand-ins for the brain, the
//! screen and the input; it opens no window, captures nothing and sends
//! nothing.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, atomic::AtomicUsize};
use std::time::Duration;

use freefall_client_core::protocol::Mode;
use freefall_windows::brain::Launch;

use crate::consent::{self, Consent};
use crate::first_run::{Outcome, Pages, Press, SETTLE};
use crate::secrets::Fake;
use crate::session::{Msg, Report, Told, Worker};
use crate::settings::Settings;
use crate::stage::{self, Stage};
use crate::supervisor::{self, Event, Host, Ready, Running, Status, Supervisor};

/// Counts the starts instead of starting anything.
struct StandIn(Arc<AtomicUsize>);
struct Nothing;

impl Running for Nothing {
    fn exited(&mut self) -> Option<String> {
        None
    }
}

impl Host for StandIn {
    type Brain = Nothing;
    fn start(&mut self, _: &Launch, _: &AtomicBool) -> Result<(Nothing, Ready), String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let ready = Ready {
            url: "ws://127.0.0.1:0".into(),
            owner_token: None,
            notes: Vec::new(),
        };
        Ok((Nothing, ready))
    }
}

fn hold(what: &str, ok: bool) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| what.to_string())
}

fn check(folder: &Path, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let settings = Settings {
        provider: Some("fake:demo".into()),
        ..Settings::default()
    };
    let consent = Consent::new(consent::path(folder));
    let launch = || supervisor::launch(&settings, &Fake::default(), folder.join("brain"));
    let starts = Arc::new(AtomicUsize::new(0));
    let (tell, heard) = channel();
    let supervisor = Supervisor::spawn(StandIn(starts.clone()), move |status| {
        let _ = tell.send(status);
    });
    let started = || starts.load(Ordering::SeqCst);
    // As the app does for a request: only a cleared launch reaches the supervisor.
    let request = || match consent.clear(launch()?) {
        Ok(cleared) => {
            supervisor.send(Event::Want(cleared));
            Ok(None)
        }
        Err(pending) => Ok::<_, String>(Some(pending)),
    };

    let Some(pending) = request()? else {
        return Err("a request went through before the first yes".into());
    };
    // Retry must not be a way around it.
    supervisor.send(Event::Retry);
    hold("the first run is not the first run", pending.first_time)?;

    let mut pages = Pages::new(pending.clone());
    pages.press(Press::Main(SETTLE));
    hold("saying no is not a no", pages.press(Press::Leave) == Outcome::Declined)?;
    hold("a request went through after a no", request()?.is_some())?;
    std::thread::sleep(Duration::from_millis(300));
    hold("a brain was started before the yes", started() == 0)?;
    say("ok: before the yes no brain starts, so no session opens");

    let mut pages = Pages::new(pending);
    let mut last = Outcome::Show;
    for _ in 0..3 {
        last = pages.press(Press::Main(SETTLE));
    }
    let Outcome::Store(names) = last else {
        return Err("the pages end without a yes".into());
    };
    hold("a request went through before the yes was kept", request()?.is_some())?;
    pages.stored(consent.record(&names));
    hold("the yes was not kept", pages.may_send())?;
    hold("the yes does not count", request()?.is_none())?;
    loop {
        match heard.recv_timeout(Duration::from_secs(5)) {
            Ok(Status::Ready(_)) => break,
            Ok(_) => {}
            Err(_) => return Err("after the yes nothing starts".into()),
        }
    }
    hold("not one start after the yes", started() == 1)?;
    say("ok: after the yes a request starts it");
    hold("the stand-in did not stop", supervisor.quit(Duration::from_secs(5)))?;
    dry_run(say)
}

/// One request, from the session thread's code to its end, on a stage.
fn dry_run(say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let stage = Stage::default();
    let heard = Rc::new(RefCell::new(Vec::new()));
    let to = heard.clone();
    let tell = Box::new(move |told| to.borrow_mut().push(told));
    let mut session = Worker::new(stage.clone(), Arc::default(), tell, Box::new(|_| ()));
    let ready = Ready {
        url: "ws://127.0.0.1:0/v1/session".into(),
        owner_token: None,
        notes: Vec::new(),
    };
    session.on(Msg::Ask(Box::new(stage::job(1, Mode::DryRun))));
    session.on(Msg::Brain(Status::For(1)));
    session.on(Msg::Brain(Status::Ready(ready)));
    let done = |heard: &Vec<Told>| heard.iter().any(|t| matches!(t, Told::Run(_, r) if r.is_the_end()));
    for _ in 0..100 {
        session.turn(Duration::from_millis(1));
        stage.answer();
        if done(&heard.borrow()) {
            break;
        }
    }
    session.on(Msg::Quit);
    let heard = heard.borrow();
    if heard.last() != Some(&Told::Run(1, Report::Done)) {
        return Err(format!("the dry run did not end well: {:?}", heard.last()));
    }
    hold("the brain got no request", stage.requests().len() == 1)?;
    hold("a dry run used the mouse or the keyboard", stage.posted() == 0)?;
    hold("the session stayed open", stage.closed() == 1)?;
    say("ok: a dry run ends, with nothing captured, clicked or typed");
    Ok(())
}

/// The exit status: 0 when everything held.
pub fn main(say: &mut dyn FnMut(&str)) -> i32 {
    let folder = std::env::temp_dir().join(format!("parachute-self-test-{}", std::process::id()));
    let result = check(&folder, say);
    let _ = std::fs::remove_dir_all(&folder);
    match result {
        Ok(()) => {
            say("self-test: passed");
            0
        }
        Err(why) => {
            say(&format!("self-test: FAILED: {why}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_passes() {
        let mut said = Vec::new();
        assert_eq!(super::main(&mut |l| said.push(l.to_string())), 0, "{said:?}");
        assert_eq!(said.len(), 4);
    }
}
