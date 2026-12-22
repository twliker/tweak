# 고쳐 쓰는 라이브러리

## gpui-pre-windows 0.3.14 (Apache-2.0)

crates.io의 `gpui-pre-windows` 0.3.14를 그대로 가져와 `src/alpha_correction.hlsl`(글씨 굵기)과 `src/direct_write.rs`(자간), `src/events.rs`(창 옮기기)를 고쳤다. 루트 `Cargo.toml`의 `[patch.crates-io]`가 이것을 쓴다.

### 글씨 굵기 (`alpha_correction.hlsl`)

- **고친 까닭:** 원래는 글씨가 밝을수록 대비를 줄여, 어두운 창의 밝은 글씨가 TW-Overlay(Chromium)보다 8~12% 얇게 보였다. 설정으로 바꿀 수 없다.
- **고친 내용:** 글씨 색과 상관없이 같은 대비를 쓴다. 불투명한 창은 Windows 값 그대로, 투명한 창(HUD·알림)은 그 0.7배다.
  0.7은 화면에서 쓰는 색 20쌍을 두 앱으로 그려 획의 양을 재서 정했다.

### 자간 (`direct_write.rs`)

- **고친 까닭:** GPUI에는 자간(CSS `letter-spacing`)이 없어 TW-Overlay의 작은 제목보다 좁아 보였다.
- **고친 내용:** 글꼴 기능 목록에 `TWls`(글자 크기의 1/1000 단위)가 있으면 DirectWrite의 `SetCharacterSpacing`으로 글자마다 뒤를 띄운다.
  폭 재기·줄바꿈·줄임표도 띄운 폭을 따른다. 쓰는 쪽은 `crates/tw-app/src/window_look.rs`의 `LetterSpacing`.

### 창 옮기기 (`events.rs`)

- **고친 까닭:** GPUI는 창 위치만 바뀌어도 창 전체를 다시 그린다. 게임 창을 끌면 따라가는 창마다 매번 그려 버벅였다.
- **고친 내용:** 창에 `TWeakQuietMove` 속성이 있는 동안에는 옮겨졌다는 알림을 보내지 않는다.
  쓰는 쪽(`tw_win32::OverlayWindow::shift`)이 다 옮긴 뒤 `bounds_changed`를 한 번 부른다.

GPUI를 올릴 때: 새 버전을 다시 가져와 같은 곳을 고치고 버전을 맞춘다. 버전이 다르면 이 폴더가 쓰이지 않고 cargo가
"patch was not used"라고 알린다.
