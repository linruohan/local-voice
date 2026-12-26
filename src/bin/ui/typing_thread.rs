use std::sync::mpsc;
use std::sync::Arc;

use super::typewrite::{control_of, type_if_focused, write_typed};
use super::{TypeCmd, TypeJob, VoiceApp};

impl VoiceApp {
    pub(super) fn enqueue_type(&mut self, command: TypeCmd) {
        if self.typing.type_tx.is_none() {
            let (text_tx, text_rx) = mpsc::channel::<TypeJob>();
            let (result_tx, result_rx) = mpsc::channel();
            let waker = self.waker.clone();
            let target = Arc::clone(&self.typing.type_target);
            let native = Arc::clone(&self.typing.type_native);
            let generation = Arc::clone(&self.typing.type_generation);
            std::thread::spawn(move || {
                let mut typed = String::new();
                while let Ok(job) = text_rx.recv() {
                    if job.generation != generation.load(std::sync::atomic::Ordering::Relaxed) {
                        let _ = result_tx.send(Ok(()));
                        continue;
                    }
                    let result = match job.command {
                        TypeCmd::Reset => {
                            typed.clear();
                            Ok(())
                        }
                        TypeCmd::Live(text) => {
                            let previous = typed.clone();
                            let outcome =
                                type_if_focused(&target, &native, &previous, &text, |snapshot| {
                                    write_typed(control_of(&target), &previous, &text, snapshot)
                                })
                                .map_err(|error| format!("{error:#}"));
                            if outcome.is_ok() {
                                typed = text;
                            }
                            outcome
                        }
                        TypeCmd::Commit(text) => {
                            let previous = typed.clone();
                            let outcome =
                                type_if_focused(&target, &native, &previous, &text, |snapshot| {
                                    write_typed(control_of(&target), &previous, &text, snapshot)
                                })
                                .map_err(|error| format!("{error:#}"));
                            typed.clear();
                            outcome
                        }
                        TypeCmd::Replace { previous, next } => {
                            let outcome =
                                type_if_focused(&target, &native, &previous, &next, |snapshot| {
                                    write_typed(control_of(&target), &previous, &next, snapshot)
                                })
                                .map_err(|error| format!("{error:#}"));
                            typed.clear();
                            outcome
                        }
                    };
                    let _ = result_tx.send(result);
                    if let Some(waker) = &waker {
                        waker.wake();
                    }
                }
            });
            self.typing.type_tx = Some(text_tx);
            self.typing.type_rx = Some(result_rx);
        }
        if let Some(sender) = &self.typing.type_tx {
            let job = TypeJob {
                generation: self
                    .typing
                    .type_generation
                    .load(std::sync::atomic::Ordering::Relaxed),
                command,
            };
            if sender.send(job).is_err() {
                self.typing.type_tx = None;
                self.typing.type_rx = None;
                self.status = "无法输入到光标：输入线程已退出".to_string();
            }
        }
    }
}
