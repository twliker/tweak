// 가이드 검색: 모든 설명서의 제목과 본문에서 찾는다. 작은 화면에서는 메뉴를 접어 둔다.
(() => {
  const menu = document.querySelector('.menu'), input = document.getElementById('find');
  const found = document.getElementById('found'), nav = menu.querySelector('nav');
  if (matchMedia('(max-width: 960px)').matches) menu.open = false;
  input.addEventListener('input', () => {
    const words = input.value.toLowerCase().split(/\s+/).filter(Boolean);
    found.hidden = !words.length; nav.hidden = !!words.length;
    found.replaceChildren();
    if (!words.length) return;
    const hits = DOCS.map(([id, title, text]) => {
      const low = text.toLowerCase();
      if (!words.every(w => low.includes(w) || title.toLowerCase().includes(w))) return null;
      return { id, title, text, at: low.indexOf(words[0]), top: title.toLowerCase().includes(words[0]) ? 0 : 1 };
    }).filter(Boolean).sort((a, b) => a.top - b.top);
    for (const h of hits) {
      const li = document.createElement('li'), a = document.createElement('a'), p = document.createElement('span');
      a.href = `../${h.id}/`; a.textContent = h.title;
      p.textContent = h.at < 0 ? '' : '…' + h.text.slice(Math.max(0, h.at - 14), h.at + 40) + '…';
      a.append(p); li.append(a); found.append(li);
    }
    if (!hits.length) { const li = document.createElement('li'); li.textContent = '찾는 내용이 없습니다. 다른 말로 입력해 보세요.'; found.append(li); }
  });
})();
