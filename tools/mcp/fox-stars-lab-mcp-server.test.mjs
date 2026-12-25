import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const prototype = fileURLToPath(new URL('./fox-stars-lab-mcp-server.mjs', import.meta.url));
const fixtureToken = 'fixture-search-scope';
const search = {
  method: 'tools/call',
  params: { name: 'fox_stars_search', arguments: { query: 'vector', limit: 1 } },
};

async function createFixture(t, searchScope, mode) {
  const requests = [];
  const server = createServer((request, response) => {
    const url = new URL(request.url, 'http://127.0.0.1');
    requests.push([request.method, url.pathname, url.searchParams.get('q'), request.headers.authorization]);
    response.setHeader('Content-Type', 'application/json');
    if (url.pathname === '/v1/health') {
      if (mode === 'redirect') return response.writeHead(302, { Location: '/unexpected' }).end();
      if (mode === 'large') return response.end('x'.repeat(1024 * 1024 + 1));
      response.end(JSON.stringify({ ok: true, searchScope }));
    } else if (url.pathname === '/v1/search' && request.headers.authorization === 'Bearer fixture-search-scope') {
      if (url.searchParams.get('q') !== 'vector') return response.end(JSON.stringify({ items: [], totalCount: 0 }));
      response.end(JSON.stringify({
        items: [{
          id: 'fixture1',
          fullName: 'fixture/vector-tool',
          readingLabel: '在用',
          oneLiner: '本机向量示例',
          noteMd: '模拟私密备注',
          tags: ['私人标签哨兵'],
          trialNote: '试用结论哨兵',
          localCaptureSources: [{ body: '原帖哨兵', note: '推荐备注哨兵' }],
          rawMarkdown: '模拟正文',
          sourcePath: '仅本机路径',
          matchedFields: ['fullName'],
        }],
        totalCount: 1,
      }));
    } else {
      response.writeHead(403).end('{}');
    }
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise((resolve, reject) => server.close((error) => error ? reject(error) : resolve())));
  return { origin: 'http://127.0.0.1:' + server.address().port, requests };
}

async function callPrototype(origin, requests) {
  const child = spawn(process.execPath, [prototype], {
    env: { FSL_MCP_API_URL: origin, FSL_MCP_READ_TOKEN: fixtureToken },
    signal: AbortSignal.timeout(10_000),
  });
  const completed = once(child, 'close');
  let stdout = '';
  let stderr = '';
  child.stdout.setEncoding('utf8').on('data', (chunk) => { stdout += chunk; });
  child.stderr.setEncoding('utf8').on('data', (chunk) => { stderr += chunk; });
  child.stdin.end(requests.map((request, index) => JSON.stringify({
    jsonrpc: '2.0', id: index + 1, ...request,
  })).join('\n') + '\n');
  const [code] = await completed;
  assert.equal(code, 0, stderr);
  return new Map(stdout.trim().split('\n').map((line) => {
    const reply = JSON.parse(line);
    return [reply.id, reply];
  }));
}

test('只读 MCP 使用检索权限并返回当前接口的卡片字段', async (t) => {
  const api = await createFixture(t, 'search:read');
  const replies = await callPrototype(api.origin, [
    { method: 'initialize' },
    { method: 'tools/list' },
    { method: 'tools/call', params: { name: 'fox_stars_health' } },
    search,
  ]);
  assert.equal(replies.get(1).result.protocolVersion, '2024-11-05');
  assert.deepEqual(replies.get(2).result.tools.map((tool) => tool.name), ['fox_stars_health', 'fox_stars_search']);
  assert.deepEqual(JSON.parse(replies.get(3).result.content[0].text), { ok: true });
  const result = JSON.parse(replies.get(4).result.content[0].text);
  assert.equal(result.returnedCount, 1);
  assert.equal(result.items[0].fullName, 'fixture/vector-tool');
  assert.equal(result.items[0].readStatus, '在用');
  assert.equal(result.items[0].oneLinerZh, '本机向量示例');
  assert.equal(result.items[0].noteMd, undefined);
  assert.doesNotMatch(JSON.stringify(result), /模拟私密备注|模拟正文|仅本机路径|哨兵|localCaptureSources|trialNote/);
  assert.deepEqual(api.requests.filter((request) => request[1] === '/v1/search'), [
    ['GET', '/v1/search', 'vector', 'Bearer ' + fixtureToken],
  ]);
});

test('只读 MCP 等待本机接口声明检索权限', async (t) => {
  const api = await createFixture(t, undefined);
  const replies = await callPrototype(api.origin, [search]);
  assert.match(replies.get(1).error.message, /尚未声明检索专用权限/);
  assert.deepEqual(api.requests, [['GET', '/v1/health', null, undefined]]);
});

test('只读 MCP 将查询回显与命中分开，私密词和不存在词都没有结果', async (t) => {
  const api = await createFixture(t, 'search:read');
  const terms = ['模拟私密备注', '模拟正文', '仅本机路径', '私人标签哨兵', '试用结论哨兵', '原帖哨兵', '推荐备注哨兵', '不存在'];
  const replies = await callPrototype(api.origin, terms.map((query) => ({
    method: 'tools/call', params: { name: 'fox_stars_search', arguments: { query } },
  })));
  terms.forEach((query, index) => {
    const page = JSON.parse(replies.get(index + 1).result.content[0].text);
    assert.deepEqual(page, { query, totalCount: 0, returnedCount: 0, items: [] });
  });
  assert.equal(api.requests.length, 2 * terms.length);
  assert.ok(api.requests.every(([method, path]) => method === 'GET' && ['/v1/health', '/v1/search'].includes(path)));
});

for (const mode of ['redirect', 'large']) {
  test('只读 MCP 在健康检查阶段停止 ' + (mode === 'redirect' ? '跳转' : '超限响应'), async (t) => {
    const api = await createFixture(t, 'search:read', mode);
    const replies = await callPrototype(api.origin, [search]);
    const message = replies.get(1).error.message;
    assert.ok(message && !message.includes(fixtureToken));
    if (mode === 'large') assert.match(message, /超过大小上限/);
    assert.deepEqual(api.requests, [['GET', '/v1/health', null, undefined]]);
  });
}
