//! 알림 소리 차례 (기존 `assets/audio-playback.ts`의 재생 큐·중복 제한과 `index.html`의 재생 조건).
//!
//! - 서로 다른 알림 소리는 차례로 울린다. 하나가 끝나면 0.5초 쉬고 다음을 울린다.
//! - 같은 소리는 0.8초 안에 다시 울리지 않는다.
//! - 전체 음소거면 울리지 않고, 게임이 꺼져 있으면 "게임 종료 시에도 알림" 설정이 없을 때 울리지 않는다.
//!
//! 실제 재생은 바깥(`tw-win32`)이 하고, 여기는 언제 무엇을 울릴지만 정한다.

use std::collections::VecDeque;

/// 한 소리가 끝난 뒤 다음 소리까지 쉬는 시간 (기존 `transitionDelayMs`)
pub const TRANSITION_MS: i64 = 500;
/// 같은 소리 중복 제한 (기존 `createSoundThrottle`의 `intervalMs`)
pub const THROTTLE_MS: i64 = 800;
const THROTTLE_MAX: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundRequest {
    /// 기본 소리는 파일 이름, 사용자 소리는 `custom_`로 시작한다
    pub file: String,
    /// 0~100
    pub volume: u8,
}

/// 실제 알림(미리 듣기가 아닌)을 울려도 되는지.
pub fn alert_sound_allowed(
    master_mute: bool,
    game_running_or_minimized: bool,
    notify_when_game_closed: bool,
) -> bool {
    !master_mute && (game_running_or_minimized || notify_when_game_closed)
}

/// 같은 소리를 짧은 간격으로 다시 울리지 않게 한다.
#[derive(Debug, Default)]
pub struct SoundThrottle {
    /// 넣은 순서대로
    played: Vec<(String, i64)>,
}

impl SoundThrottle {
    pub fn should_play(&mut self, file: &str, now: i64) -> bool {
        self.played
            .retain(|(_, at)| !(now < *at || now - *at >= THROTTLE_MS));
        if self.played.iter().any(|(f, _)| f == file) {
            return false;
        }
        self.played.push((file.to_string(), now));
        if self.played.len() > THROTTLE_MAX {
            self.played.remove(0);
        }
        true
    }
}

#[derive(Debug, Default)]
enum Stage {
    #[default]
    Idle,
    /// 울리는 중 (실제 재생이 끝났는지 바깥에서 알려 준다)
    Playing,
    /// 끝나고 쉬는 중. 이 시각이 되면 다음을 울린다
    Resting(i64),
}

/// 알림 소리 큐.
#[derive(Debug, Default)]
pub struct SoundQueue {
    queue: VecDeque<SoundRequest>,
    stage: Stage,
}

impl SoundQueue {
    /// 차례에 넣는다. 아무것도 울리지 않고 있으면 바로 울릴 소리를 돌려준다.
    pub fn enqueue(&mut self, sound: SoundRequest) -> Option<SoundRequest> {
        self.queue.push_back(sound);
        match self.stage {
            Stage::Idle => self.start_next(),
            _ => None,
        }
    }

    /// 미리 듣기: 기다리던 소리를 버리고 바로 울린다.
    pub fn interrupt(&mut self, sound: SoundRequest) -> SoundRequest {
        self.queue.clear();
        self.stage = Stage::Playing;
        sound
    }

    /// 매 프레임 부른다. `audio_playing`은 실제 재생이 아직 울리는 중인지. 지금 울릴 소리를 돌려준다.
    pub fn poll(&mut self, now: i64, audio_playing: bool) -> Option<SoundRequest> {
        match self.stage {
            Stage::Playing if !audio_playing => {
                self.stage = Stage::Resting(now + TRANSITION_MS);
                None
            }
            Stage::Resting(at) if now >= at => self.start_next(),
            _ => None,
        }
    }

    pub fn pending(&self) -> usize {
        self.queue.len()
    }

    pub fn is_busy(&self) -> bool {
        !matches!(self.stage, Stage::Idle)
    }

    fn start_next(&mut self) -> Option<SoundRequest> {
        let next = self.queue.pop_front();
        self.stage = if next.is_some() {
            Stage::Playing
        } else {
            Stage::Idle
        };
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(file: &str) -> SoundRequest {
        SoundRequest {
            file: file.into(),
            volume: 70,
        }
    }

    #[test]
    fn plays_in_order_with_rest() {
        let mut q = SoundQueue::default();
        assert_eq!(q.enqueue(s("a.mp3")), Some(s("a.mp3")));
        assert_eq!(q.enqueue(s("b.mp3")), None);
        assert_eq!(q.poll(100, true), None);
        // a가 끝났다: 0.5초 쉰다
        assert_eq!(q.poll(1_000, false), None);
        assert_eq!(q.poll(1_499, false), None);
        assert_eq!(q.poll(1_500, false), Some(s("b.mp3")));
        assert_eq!(q.pending(), 0);
        assert_eq!(q.poll(1_600, false), None);
        assert!(q.is_busy());
        assert_eq!(q.poll(2_100, false), None);
        assert!(!q.is_busy());
        assert_eq!(q.enqueue(s("c.mp3")), Some(s("c.mp3")));
    }

    #[test]
    fn interrupt_drops_waiting() {
        let mut q = SoundQueue::default();
        q.enqueue(s("a.mp3"));
        q.enqueue(s("b.mp3"));
        assert_eq!(q.interrupt(s("p.mp3")), s("p.mp3"));
        assert_eq!(q.pending(), 0);
    }

    #[test]
    fn throttle_same_sound() {
        let mut t = SoundThrottle::default();
        assert!(t.should_play("a", 0));
        assert!(!t.should_play("a", 799));
        assert!(t.should_play("b", 799));
        assert!(t.should_play("a", 800));
        // 시계가 거꾸로 가면 기록을 버린다
        assert!(t.should_play("b", 100));
    }

    #[test]
    fn gate() {
        assert!(alert_sound_allowed(false, true, false));
        assert!(!alert_sound_allowed(true, true, true));
        assert!(!alert_sound_allowed(false, false, false));
        assert!(alert_sound_allowed(false, false, true));
    }
}
