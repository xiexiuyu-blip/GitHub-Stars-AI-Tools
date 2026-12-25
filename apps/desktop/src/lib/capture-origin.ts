// 这里只判定粘贴时的原帖，保存与关联由后端再次核对。只按推文编号合并别名。
const address = /^(?:https?:\/\/)?(?:www\.|mobile\.)?(?:x|twitter)\.com\/[a-z0-9_]+\/status(?:es)?\/([0-9]+)(?:[/?#][^\s]*)?$/i;

export function postId(url: string) {
  return address.exec(url.trim())?.[1];
}

export function sameAddress(a: string, b: string) {
  const id = postId(a);
  return id ? id === postId(b) : a.trim() === b.trim();
}

export function suggestedSource(text: string): string {
  if (text.length > 128 * 1024) return '';
  const first = text.trimStart().split('\n', 1)[0].trim();
  if (postId(first)) return first;
  let url = '';
  for (const token of text.match(/[a-zA-Z0-9._~:/?#\[\]@!$&()*+,;=%-]+/g) ?? []) {
    const item = token.replace(/^[(*[]+/, '').split(')')[0];
    if (item.length > 2048 || !postId(item)) continue;
    if (url && !sameAddress(url, item)) return '';
    url ||= item;
  }
  return url;
}

export function sourceBody(text: string, url: string) {
  const content = text.trimStart();
  const end = content.indexOf('\n');
  if (end < 0 || !postId(url) || !sameAddress(content.slice(0, end), url)) return text;
  return content.slice(end + 1);
}
