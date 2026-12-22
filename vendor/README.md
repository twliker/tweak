# 고쳐 쓰는 라이브러리

## gpui-pre-windows 0.3.14 (Apache-2.0)

crates.io의 `gpui-pre-windows` 0.3.14를 그대로 가져와 `src/alpha_correction.hlsl`만 고쳤다. 루트 `Cargo.toml`의 `[patch.crates-io]`가 이것을 쓴다.

- **고친 까닭:** 원래는 글씨가 밝을수록 대비를 줄여, 어두운 창의 밝은 글씨가 TW-Overlay(Chromium)보다 8~12% 얇게 보였다. 설정으로 바꿀 수 없다.
- **고친 내용:** 글씨 색과 상관없이 같은 대비를 쓴다. 불투명한 창은 Windows 값 그대로, 투명한 창(HUD·알림)은 그 0.7배다.
  0.7은 화면에서 쓰는 색 20쌍을 두 앱으로 그려 획의 양을 재서 정했다.

GPUI를 올릴 때: 새 버전을 다시 가져와 같은 곳을 고치고 버전을 맞춘다. 버전이 다르면 이 폴더가 쓰이지 않고 cargo가
"patch was not used"라고 알린다.
