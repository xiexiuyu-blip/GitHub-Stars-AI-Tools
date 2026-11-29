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

async function createFixture(t, searchScope) {
  const requests = [];
  const server = createServer((request, response) => {
    const url = new URL(request.url, 'http://127.0.0.1');
    requests.push([request.method, url.pathname, url.searchParams.get('q'), request.headers.authorization]);
    response.setHeader('Content-Type', 'application/json');
    if (url.pathname === '/v1/health') {
      response.end(JSON.stringify({ ok: true, searchScope }));
    } else if (url.pathname === '/v1/search' && request.headers.authorization === 'Bearer fixture-search-scope') {
      response.end(JSON.stringify({
        items: [{
          id: 'fixture1',
          fullName: 'fixture/vector-tool',
          readingLabel: '在用',
          oneLiner: '本机向量示例',
          noteMd: '模拟私密备注',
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
