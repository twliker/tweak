//! 테일즈위버 채팅 로그 해석.
//!
//! 파일 읽기·인코딩·tail은 여기서 하지 않는다(별도 crate). 여기는 "로그 한 줄 → 이벤트"만 맡는다.

pub mod buffs;
pub mod channels;
pub mod content;
pub mod items;
pub mod line;
pub mod normalizer;
pub mod parser;

pub use buffs::{BuffTrigger, BuffTriggers, TriggerPattern};
pub use channels::{COLORS, ShoutKind};
pub use content::{ContentEvent, Field};
pub use items::{AcquisitionSource, ItemAcquisition, parse_item_acquisitions};
pub use normalizer::{ChatLogLineNormalizer, normalize_chat_log_lines};
pub use parser::{ChatEvent, ChatEventKind, ChatParser};
