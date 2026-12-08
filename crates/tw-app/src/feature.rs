//! 기능(도구·HUD·화면) 등록.
//!
//! 새 기능은 [`Feature`]를 구현한 파일 하나를 `features/`에 만들고 `features::register_all`에
//! 한 줄 추가하면 된다. Dock, 트레이, 단축키는 등록된 목록을 그대로 쓰므로 고칠 필요가 없다.

use std::rc::Rc;

use gpui_kit::*;

/// 기능 식별자. 창 위치 저장 키로도 쓰므로 한 번 정하면 바꾸지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FeatureId(pub &'static str);

pub trait Feature: 'static {
    fn id(&self) -> FeatureId;
    /// Dock·메뉴에 보이는 이름
    fn title(&self) -> &'static str;
    /// Dock에 버튼을 보일지 여부 (Dock 자신 등은 false)
    fn show_in_dock(&self) -> bool {
        true
    }
    /// 창을 연다. 창 등록은 호출하는 쪽(`WindowRegistry`)이 한다.
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle>;
}

/// 등록된 기능 목록. 앱 시작 때 한 번 채우고 이후에는 읽기만 한다.
///
/// `Rc`로 보관하는 이유: `Feature::open`은 `&mut App`이 필요해서, 전역에서 꺼낸 참조를 쥔 채로
/// 부를 수 없다. 복제한 `Rc`를 들고 전역 빌림을 끝낸 뒤 연다.
#[derive(Default)]
pub struct FeatureRegistry {
    features: Vec<Rc<dyn Feature>>,
}

impl Global for FeatureRegistry {}

impl FeatureRegistry {
    pub fn register(&mut self, feature: impl Feature) {
        debug_assert!(
            self.get(feature.id()).is_none(),
            "기능 id가 겹칩니다: {:?}",
            feature.id()
        );
        self.features.push(Rc::new(feature));
    }

    pub fn get(&self, id: FeatureId) -> Option<Rc<dyn Feature>> {
        self.features.iter().find(|f| f.id() == id).cloned()
    }

    /// 글로 된 기능 id (문서 링크 등)
    pub fn find(&self, id: &str) -> Option<FeatureId> {
        self.features.iter().map(|f| f.id()).find(|f| f.0 == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Rc<dyn Feature>> {
        self.features.iter()
    }
}
