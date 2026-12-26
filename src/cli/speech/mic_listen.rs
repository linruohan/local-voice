use anyhow::Result;
use local_voice::hotkey::{HoldEvent, HoldListener, KeySpec};
use local_voice::mic::Session;

pub(super) fn start_listener(
    spec: Option<KeySpec>,
    toggling: bool,
    session: &std::sync::Arc<Session>,
) -> Result<Option<HoldListener>> {
    let mut listener = None;
    match spec {
        Some(spec) => {
            let label = spec.label().to_string();
            let pressed = std::sync::Arc::clone(&session);
            listener = Some(HoldListener::start(spec, move |event| match event {
                HoldEvent::Down => {
                    if toggling {
                        if pressed.is_recording() {
                            let _ = pressed.release();
                        } else {
                            let _ = pressed.press();
                        }
                    } else {
                        let _ = pressed.press();
                    }
                }
                HoldEvent::Up => {
                    if !toggling {
                        let _ = pressed.release();
                    }
                }
                HoldEvent::RedoDown
                | HoldEvent::RedoUp
                | HoldEvent::Correct
                | HoldEvent::SnippetDown
                | HoldEvent::SnippetUp
                | HoldEvent::RememberWord
                | HoldEvent::TempWord
                | HoldEvent::ForgetWord
                | HoldEvent::CorrectLast => {}
            })?);
            if toggling {
                println!("press {label} to start, press again to stop, Ctrl+C to quit");
            } else {
                println!("hold {label} to talk, release to stop, Ctrl+C to quit");
            }
        }
        None => println!("listening, Ctrl+C to quit"),
    }
    Ok(listener)
}
