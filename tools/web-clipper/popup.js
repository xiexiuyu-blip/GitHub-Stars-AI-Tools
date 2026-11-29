const preview = document.querySelector('#preview');
const copy = document.querySelector('#copy');
const feedback = document.querySelector('#status');

async function prepareClip() {
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (!tab?.url || !Number.isInteger(tab.id)) {
      feedback.textContent = '打开一个网页后重试。';
      return;
    }
    const url = new URL(tab.url);
    if (url.protocol !== 'https:' && url.protocol !== 'http:') {
      feedback.textContent = '这个页面暂时无法剪藏。';
      return;
    }
    const [selection] = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: () => window.getSelection()?.toString().trim().slice(0, 12_000).toWellFormed() ?? '',
    }).catch(() => []);
    const title = tab.title?.trim().slice(0, 300).toWellFormed();
    preview.value = [url.href, title, selection?.result].filter(Boolean).join('\n\n');
    copy.disabled = false;
    feedback.textContent = '复制后粘贴到 Fox Stars Lab 的「收集」。';
  } catch {
    feedback.textContent = '读取当前网页失败，请重试。';
  }
}

copy.addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText(preview.value);
    feedback.textContent = '已复制。';
  } catch {
    preview.select();
    feedback.textContent = '复制失败，已选中内容，可手动复制。';
  }
});

void prepareClip();
