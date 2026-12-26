use local_voice::audio::TARGET_RATE;

use super::VoiceApp;

impl VoiceApp {
    pub(super) fn finish_enroll_recording(&mut self) {
        let Some(index) = self.jobs.enroll_slot.take() else {
            if let Some(mut recorder) = self.jobs.recorder.take() {
                let _ = recorder.stop();
            }
            return;
        };
        let Some(mut recorder) = self.jobs.recorder.take() else {
            return;
        };
        match recorder.stop() {
            Ok(samples) => {
                let seconds = samples.len() as f32 / TARGET_RATE as f32;
                if seconds < 2.0 {
                    self.status = "这段太短，至少 2 秒".to_string();
                } else {
                    self.jobs.clips[index] = Some(samples);
                    self.status = "这段已录好".to_string();
                }
            }
            Err(error) => self.status = format!("录制失败：{error}"),
        }
    }

    pub(super) fn poll_enroll_recorder(&mut self) {
        if self
            .jobs
            .recorder
            .as_ref()
            .is_some_and(local_voice::enroll::Recorder::is_finished)
        {
            self.finish_enroll_recording();
        }
    }

    pub(super) fn enrollment_clips(&self) -> Option<Vec<Vec<f32>>> {
        let mut clips = Vec::with_capacity(3);
        for clip in &self.jobs.clips {
            clips.push(clip.clone()?);
        }
        Some(clips)
    }

    pub(super) fn recorded_clip_count(&self) -> usize {
        self.jobs.clips.iter().filter(|clip| clip.is_some()).count()
    }
}
