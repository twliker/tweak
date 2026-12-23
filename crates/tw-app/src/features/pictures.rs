//! 계산기 창들이 글 옆에 함께 보여 주는 게임 그림 (캐릭터, 스킬, 코어, 콘텐츠, 재료).
//!
//! 기능 계약
//! - 그림은 알아보기 쉽게 돕는 것이라, 없으면 자리를 만들지 않고 글만 보인다.
//! - 콘텐츠 그림은 이름에 든 낱말로 찾는다. 앞에 있는 낱말이 먼저다.

use gpui_kit::*;

use crate::assets::asset_file;

/// `assets/img` 안의 그림. 정한 크기 안에 비율을 지켜 넣는다.
pub fn picture(rel: &str, width: f32, height: f32) -> Option<Img> {
    let path = asset_file(&format!("img/{rel}"))?;
    Some(
        img(path)
            .w(px(width))
            .h(px(height))
            .flex_none()
            .object_fit(ObjectFit::Contain),
    )
}

pub fn character(name: &str) -> String {
    format!("characters/{name}.png")
}

pub fn skill(icon: &str) -> String {
    format!("skills/{icon}")
}

/// 지역 코어 (`abyss`, `eclipse`, `mercurial`, `rubicona`)
pub fn core(id: &str) -> String {
    format!("cores/{id}.png")
}

/// 이름에 든 낱말 → `assets/img/contents`의 그림
const CONTENTS: &[(&str, &str)] = &[
    ("심층", "어비스"),
    ("어비스", "어비스"),
    ("신조", "신조의 둥지"),
    ("차원의 틈", "차원의 틈"),
    ("지하요새", "차원의 틈"),
    ("오를리", "오를리 방어전"),
    ("보급품", "보급품 탈환"),
    ("훈련소", "훈련소"),
    ("최후의 결전", "최후의 결전"),
    ("토벌전", "이클립스 토벌전"),
    ("아페티리아", "아페티리아"),
    ("환희와 슬픔 (일반) · 설계자", "응시하는 슬픔"),
    ("환희와 슬픔 (어려움) · 설계자", "응시하는 슬픔"),
    ("환희", "추종하는 환희"),
    ("슬픔", "응시하는 슬픔"),
    ("로카고스", "로카고스"),
    ("에토스", "에토스"),
    ("체리아", "체리아"),
    ("라이코스", "라이코스"),
    ("마티아", "마티아"),
    ("티로로스", "티로로스"),
    ("이클립스 보스", "로카고스"),
    ("이클립스 6보스", "로카고스"),
    ("샐리온", "샐리온"),
    ("샐레아나", "샐레아나"),
    ("실라이론", "실라이론"),
    ("실반", "실반"),
    ("루미너스", "루미너스"),
    ("골고다", "골고다 협곡"),
    ("공허의 영역", "공허의 영역"),
    ("오딘", "시오칸하임 오딘"),
    ("시오칸하임", "시오칸하임 보스"),
    ("베스티지", "베스티지"),
    ("어밴던로드", "어밴던로드"),
    ("번뜩이는 분노", "번뜩이는 분노"),
    ("분노하는 갈망", "팔색조 언덕"),
    ("팔색조의 꿈", "팔색조의 꿈"),
    ("혼란의 대지", "혼란한 대지"),
    ("채굴장", "설계자의 채굴장"),
    ("별동대", "별동대"),
    // 고대 렐릭의 성소는 이름이 `7~10단계`처럼 단계뿐이다
    ("단계", "고대 렐릭"),
];

pub fn content(name: &str) -> Option<String> {
    CONTENTS
        .iter()
        .find(|(word, _)| name.contains(word))
        .map(|(_, file)| format!("contents/{file}.png"))
}

/// 숙제 ID에 든 낱말 → `assets/img`의 그림. 앞에 있는 낱말이 먼저다.
const HOMEWORK: &[(&str, &str)] = &[
    ("lokagos", "contents/로카고스.png"),
    ("ethos", "contents/에토스.png"),
    ("cheria", "contents/체리아.png"),
    ("matias", "contents/마티아.png"),
    ("lycos", "contents/라이코스.png"),
    ("tyrorost", "contents/티로로스.png"),
    ("sylvan", "contents/실반.png"),
    ("salion", "contents/샐리온.png"),
    ("silyron", "contents/실라이론.png"),
    ("saleana", "contents/샐레아나.png"),
    ("luminous", "contents/루미너스.png"),
    ("weekly-abyss-dungeon", "contents/어비스.png"),
    ("weekly-abyss-core-master", "contents/어비스.png"),
    ("weekly-abyss-boss-ex", "contents/어비스.png"),
    ("weekly-abyss-climb", "contents/어비스.png"),
    ("weekly-fortress-ghost", "contents/차원의 틈.png"),
    (
        "weekly-eclipse-recapture-supplies",
        "contents/보급품 탈환.png",
    ),
    ("weekly-apethiria", "contents/아페티리아.png"),
    ("weekly-moon-queen", "contents/훈련소.png"),
    ("weekly-eclipse-boss", "contents/이클립스 토벌전.png"),
    ("weekly-final-battle", "contents/최후의 결전.png"),
    ("weekly-shinjo-nest", "contents/신조의 둥지.png"),
    ("weekly-orly-defense", "contents/오를리 방어전.png"),
    ("weekly-eclipse-special-force", "contents/별동대.png"),
    ("daily-golgotha", "contents/골고다 협곡.png"),
    ("daily-void-realm", "contents/공허의 영역.png"),
    ("daily-psiky", "../items/프시키의파편고정.png"),
    ("weekly-rune-dungeon", "../items/룬의결정.png"),
    ("daily-joy", "contents/추종하는 환희.png"),
    ("daily-sorrow", "contents/응시하는 슬픔.png"),
    ("daily-eta-", "eta/lapis.png"),
    ("weekly-tesis-core", "tesis-core/core_box.png"),
    ("daily-sun-relic", "calc/relic.png"),
    ("weekly-ancient-relic", "calc/relic.png"),
    ("weekly-abyss-treasure", "contents/심연의 보물창고.png"),
    ("weekly-power-root", "contents/힘의 근원.png"),
    ("weekly-digsite", "contents/발굴지.png"),
    ("daily-tirkalrag", "contents/티르칼라그.png"),
    ("weekly-prava-defense", "contents/프라바 방어전.png"),
    ("weekly-catacomb", "contents/망각의 카타콤.png"),
    ("weekly-abandon-road", "contents/어밴던로드.png"),
    ("weekly-crown", "calc/crown.png"),
    ("weekly-thursday-clean", "contents/목요일 청소.png"),
    ("weekly-eternal-floor", "contents/이터널 플로어.png"),
    ("weekly-vestige", "contents/베스티지.png"),
    ("weekly-siokan-boss", "contents/시오칸하임 보스.png"),
    ("weekly-siokan-odin", "contents/시오칸하임 오딘.png"),
    ("daily-pitta", "contents/팔색조 언덕.png"),
    ("daily-club-boss", "contents/클럽 보스.png"),
    ("daily-confused-land", "contents/혼란한 대지.png"),
    ("daily-colorless-land", "contents/색을 잃은 땅.png"),
    ("daily-architect-mine", "contents/설계자의 채굴장.png"),
    ("weekly-emotion-isolation", "contents/감정 격리실.png"),
];

/// 숙제 줄의 그림. 이름은 사용자가 바꿀 수 있어 ID로 찾는다.
pub fn homework(id: &str) -> Option<&'static str> {
    HOMEWORK
        .iter()
        .find(|(word, _)| !id.starts_with("custom-") && id.contains(word))
        .map(|(_, file)| *file)
}

/// 계수 계산기 추가 칸과 대미지 설정 칸의 그림
pub fn calc_field(key: &str) -> Option<&'static str> {
    Some(match key {
        "polish.armor" | "polish.weapon" => "calc/polish.png",
        k if k.starts_with("polish.") => "calc/gloss.png",
        k if k.starts_with("siena") => "calc/siena.png",
        "x.siena" => "calc/siena.png",
        "gem" => "calc/gem.png",
        "kindDamage" => "calc/weapon_option.png",
        "relicAtk" => "calc/relic_atk.png",
        "title" => "calc/title.png",
        "weak" => "calc/weak.png",
        "judge" => "calc/judge.png",
        "linkCrit" => "calc/crit.png",
        "linkFinal" => "calc/final.png",
        "setMercurial" => "cores/mercurial.png",
        "setAbyss" => "cores/abyss.png",
        "setEclipse" => "cores/eclipse.png",
        "setRubicona" => "cores/rubicona.png",
        "corridor" => "calc/corridor.png",
        "club" => "calc/club.png",
        "fever" => "calc/fever.png",
        "deepRune" => "calc/deep_rune.png",
        "sniper" => "calc/sniper.png",
        _ => return None,
    })
}

/// 계수 계산기 아래쪽 줄(커프, 렐릭, 칭호, 소울링크)의 그림
pub fn calc_row(id: &str) -> Option<&'static str> {
    Some(match id {
        "cuff" => "calc/cuff.png",
        "relic" => "calc/relic.png",
        "title" => "calc/title.png",
        "link" => "calc/soul_link.png",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        CONTENTS, HOMEWORK, asset_file, calc_field, calc_row, character, content, core, homework,
        skill,
    };
    use tw_core::tools::{calc_fields, damage, hit_grounds};

    fn exists(rel: &str) -> bool {
        asset_file(&format!("img/{rel}")).is_some()
    }

    #[test]
    fn every_named_picture_exists() {
        for (_, file) in CONTENTS {
            assert!(exists(&format!("contents/{file}.png")), "{file}");
        }
        for f in calc_fields::FIELDS.iter().chain(damage::FIELDS) {
            if let Some(p) = calc_field(f.key) {
                assert!(exists(p), "{}", f.key);
            }
        }
        for id in ["cuff", "relic", "title", "link"] {
            assert!(calc_row(id).is_some_and(exists), "{id}");
        }
        let data = damage::data();
        for c in &data.characters {
            assert!(exists(&character(&c.name)), "{}", c.name);
            for s in &c.skills {
                assert!(exists(&skill(&s.icon)), "{} {}", c.name, s.name);
            }
            for b in c.buffs.iter().filter(|b| !b.icon.is_empty()) {
                assert!(exists(&skill(&b.icon)), "{} {}", c.name, b.name);
            }
        }
        for m in data.monsters.iter().filter(|m| m.core != "none") {
            assert!(exists(&core(&m.core)), "{}", m.id);
        }
    }

    #[test]
    fn every_built_in_homework_has_a_picture() {
        for (_, file) in HOMEWORK {
            assert!(exists(file), "{file}");
        }
        let zones = tw_core::tools::weekly_seed::zones();
        for i in zones.iter().flat_map(|z| &z.groups).flat_map(|g| &g.items) {
            assert!(homework(&i.id).is_some(), "{}", i.id);
        }
        let list: serde_json::Value =
            serde_json::from_str(include_str!("../../../../assets/data/contents.json")).unwrap();
        for i in list.as_array().unwrap() {
            let id = i["id"].as_str().unwrap();
            assert!(homework(id).is_some(), "{id}");
        }
        assert_eq!(homework("custom-ethos"), None);
    }

    #[test]
    fn finds_content_pictures_by_words() {
        let of = |name: &str| content(name);
        assert_eq!(
            of("어비스 심층(지옥)").as_deref(),
            Some("contents/어비스.png")
        );
        assert_eq!(
            of("이클립스 토벌전").as_deref(),
            Some("contents/이클립스 토벌전.png")
        );
        assert_eq!(
            of("환희와 슬픔 (일반) · 설계자").as_deref(),
            Some("contents/응시하는 슬픔.png")
        );
        assert_eq!(
            of("환희와 슬픔 (일반) · 레이티아").as_deref(),
            Some("contents/추종하는 환희.png")
        );
        assert_eq!(
            of("신조 (일반)").as_deref(),
            Some("contents/신조의 둥지.png")
        );
        assert_eq!(of("모르는 곳"), None);
        let known = hit_grounds::grounds()
            .iter()
            .filter(|g| content(&g.name).is_some())
            .count();
        assert_eq!(known, hit_grounds::grounds().len());
        for g in tw_core::tools::coefficient::content_names() {
            assert!(content(g).is_some(), "{g}");
        }
    }
}
