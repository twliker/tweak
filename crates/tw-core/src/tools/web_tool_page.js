// TWeak 외부 사이트 도구: 사이트 문서마다 먼저 돌리는 스크립트 (기존 overlay-view-preload.ts의 Esc와 insertCSS).
// 아래 css 자리에 JSON 글(또는 null)이 들어간다. 사이트에서 Esc를 막지 않았으면 창 닫기를 알린다.
(() => {
  const css = __TWEAK_CSS__;
  document.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || event.defaultPrevented) return;
    queueMicrotask(() => {
      if (!event.defaultPrevented) window.ipc.postMessage('escape');
    });
  });
  if (!css) return;
  const add = () => {
    const style = document.createElement('style');
    style.textContent = css;
    (document.head || document.documentElement).appendChild(style);
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', add);
  else add();
})();
