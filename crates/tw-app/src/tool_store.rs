//! 도구 창이 쓰는 저장소 (기존 `localStorage`, 규칙은 [`tw_store::tool_storage`]).
//!
//! 도구 창은 [`store`]로 받은 [`ToolStore`]만 쓴다. 앱은 데이터 폴더의 `tool-storage.json`을,
//! 화면 테스트는 [`MemoryToolStore`]를 넣는다. 아직 넣지 않았으면 메모리 저장소를 쓴다(저장하지 않음).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::{App, Global};
use tw_store::tool_storage::ToolStorage;

pub type Changes = [(String, Option<String>)];

pub trait ToolStore {
    fn get(&self, key: &str) -> Option<String>;
    fn keys(&self) -> Vec<String>;
    /// 여러 값을 한 번에 바꾼다 (`None`이면 지운다). 실패하면 아무것도 바꾸지 않는다.
    fn apply(&self, changes: &Changes) -> Result<(), String>;
}

pub struct ToolStoreHandle(pub Rc<dyn ToolStore>);
impl Global for ToolStoreHandle {}

/// 앱 시작 때.
pub fn init(data_dir: &Path, cx: &mut App) {
    let storage: Rc<dyn ToolStore> =
        Rc::new(FileToolStore(RefCell::new(ToolStorage::open(data_dir))));
    cx.set_global(ToolStoreHandle(storage));
}

pub fn store(cx: &App) -> Rc<dyn ToolStore> {
    cx.try_global::<ToolStoreHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(MemoryToolStore::default()))
}

struct FileToolStore(RefCell<ToolStorage>);

impl ToolStore for FileToolStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.borrow().get(key).map(String::from)
    }
    fn keys(&self) -> Vec<String> {
        self.0.borrow().keys()
    }
    fn apply(&self, changes: &Changes) -> Result<(), String> {
        self.0.borrow_mut().apply(changes)
    }
}

/// 메모리 저장소 (테스트·저장소를 열기 전).
#[derive(Default)]
pub struct MemoryToolStore {
    pub values: RefCell<BTreeMap<String, String>>,
    /// 다음 저장을 실패시킨다 (테스트)
    pub fail: RefCell<bool>,
}

impl ToolStore for MemoryToolStore {
    fn get(&self, key: &str) -> Option<String> {
        self.values.borrow().get(key).cloned()
    }
    fn keys(&self) -> Vec<String> {
        self.values.borrow().keys().cloned().collect()
    }
    fn apply(&self, changes: &Changes) -> Result<(), String> {
        if *self.fail.borrow() {
            return Err("도구 값을 저장하지 못했습니다: 테스트".into());
        }
        let mut values = self.values.borrow_mut();
        for (k, v) in changes {
            match v {
                Some(v) => {
                    values.insert(k.clone(), v.clone());
                }
                None => {
                    values.remove(k);
                }
            }
        }
        Ok(())
    }
}
