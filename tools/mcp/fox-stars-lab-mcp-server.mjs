#!/usr/bin/env node
/**
 * Fox Stars Lab 只读 MCP stdio 原型。使用显式配置的本机接口和检索专用令牌。
 * 集成测试启动临时替身接口，验证握手、检索和结果字段。
 */

import path from 'node:path';
import readline from 'node:readline';
import { fileURLToPath } from 'node:url';

const SERVER_INFO = {
  name: 'fox-stars-lab-mcp-readonly',
  version: '0.1.0',
};
const PROTOCOL_VERSION = '2024-11-05';
const REQUEST_TIMEOUT_MS = 8000;
const MAX_API_RESPONSE_BYTES = 1024 * 1024;
const MAX_RPC_LINE_BYTES = 64 * 1024;
const SEARCH_SCOPE = 'search:read';

export function resolveLoopbackBaseUrl(rawUrl = process.env.FSL_MCP_API_URL) {
  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    throw new Error('请通过 FSL_MCP_API_URL 指定本机只读接口地址。');
  }
  if (
    parsed.protocol !== 'http:' ||
    parsed.hostname !== '127.0.0.1' ||
    parsed.username ||
    parsed.password ||
    parsed.pathname !== '/' ||
    parsed.search ||
    parsed.hash
  ) {
    throw new Error('只读接口地址应为 http://127.0.0.1 加端口。');
  }
  return parsed.origin;
}

function sanitizeWorkspaceItem(item) {
  if (!item || typeof item !== 'object') return null;
  return {
    id: typeof item.id === 'string' ? item.id : undefined,
    fullName: typeof item.fullName === 'string' ? item.fullName : undefined,
    description: typeof item.description === 'string' ? item.description : '',
    language: typeof item.language === 'string' ? item.language : '',
    htmlUrl: typeof item.htmlUrl === 'string' ? item.htmlUrl : '',
    starsCount: typeof item.starsCount === 'number' ? item.starsCount : 0,
    readStatus: typeof item.readingLabel === 'string' ? item.readingLabel : '',
    oneLinerZh: typeof item.oneLiner === 'string' ? item.oneLiner : '',
  };
}

async function callLocalApi(pathname, token) {
  const baseUrl = resolveLoopbackBaseUrl();
  const headers = {
    Accept: 'application/json',
  };
  if (token) {
    headers.Authorization = `Bearer ${token}`;
  }
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS);
  try {
    const response = await fetch(`${baseUrl}${pathname}`, {
      method: 'GET',
      headers,
      signal: controller.signal,
      redirect: 'error',
    });
    if (!response.ok) {
      await response.body?.cancel();
      throw new Error(`本机接口返回 HTTP ${response.status}。`);
    }
    const chunks = [];
    let size = 0;
    for await (const chunk of response.body ?? []) {
      size += chunk.byteLength;
      if (size > MAX_API_RESPONSE_BYTES) {
        throw new Error('本机接口返回的内容超过大小上限。');
      }
      chunks.push(chunk);
    }
    return JSON.parse(Buffer.concat(chunks, size).toString('utf8'));
  } finally {
    clearTimeout(timer);
  }
}

const TOOLS = [
  {
    name: 'fox_stars_health',
    description: '检查本机 Fox Stars Lab 本地 HTTP 接口是否已开启并可访问（只读）。',
    inputSchema: {
      type: 'object',
      properties: {},
      additionalProperties: false,
    },
  },
  {
    name: 'fox_stars_search',
    description:
      '在本机 Fox Stars Lab 资料库中按关键词只读检索已收藏的开源项目与中文说明（不返回私密笔记或本机路径）。',
    inputSchema: {
      type: 'object',
      properties: {
        query: {
          type: 'string',
          description: '搜索关键词（仓库名、简介或中文说明关键字），最多 200 字符',
        },
        limit: {
          type: 'integer',
          description: '返回条数上限（1–20，默认 10）',
          minimum: 1,
          maximum: 20,
        },
      },
      required: ['query'],
      additionalProperties: false,
    },
  },
];

async function executeTool(name, args = {}) {
  if (name === 'fox_stars_health') {
    const health = await callLocalApi('/v1/health');
    return {
      content: [{ type: 'text', text: JSON.stringify({ ok: health?.ok === true }) }],
    };
  }

  if (name === 'fox_stars_search') {
    const query = typeof args.query === 'string' ? args.query.trim().slice(0, 200) : '';
    if (!query) {
      return {
        isError: true,
        content: [{ type: 'text', text: '参数 query 不能为空。' }],
      };
    }
    const rawLimit = Number.isInteger(args.limit) ? args.limit : 10;
    const limit = Math.max(1, Math.min(20, rawLimit));
    const token = process.env.FSL_MCP_READ_TOKEN?.trim();
    if (!token) {
      throw new Error('请设置检索专用令牌 FSL_MCP_READ_TOKEN。');
    }
    const health = await callLocalApi('/v1/health');
    if (health?.searchScope !== SEARCH_SCOPE) {
      throw new Error('本机接口尚未声明检索专用权限。');
    }
    const page = await callLocalApi(`/v1/search?q=${encodeURIComponent(query)}`, token);
    const rawItems = Array.isArray(page?.items) ? page.items : [];
    const safeItems = rawItems
      .slice(0, limit)
      .map(sanitizeWorkspaceItem)
      .filter(Boolean);
    const payload = {
      query,
      totalCount: typeof page?.totalCount === 'number' ? page.totalCount : safeItems.length,
      returnedCount: safeItems.length,
      items: safeItems,
    };
    return {
      content: [{ type: 'text', text: JSON.stringify(payload, null, 2) }],
    };
  }

  throw Object.assign(new Error(`未知只读工具：${name}`), { code: -32602 });
}

export async function handleRpcMessage(message) {
  if (!message || typeof message !== 'object' || message.jsonrpc !== '2.0') {
    return {
      jsonrpc: '2.0',
      id: message?.id ?? null,
      error: { code: -32600, message: 'Invalid Request' },
    };
  }

  const { id, method, params } = message;
  // JSON-RPC 通知无 id，不返回响应
  if (id === undefined) {
    return null;
  }

  try {
    if (method === 'initialize') {
      return {
        jsonrpc: '2.0',
        id,
        result: {
          protocolVersion: PROTOCOL_VERSION,
          capabilities: { tools: {} },
          serverInfo: SERVER_INFO,
        },
      };
    }
    if (method === 'ping') {
      return { jsonrpc: '2.0', id, result: {} };
    }
    if (method === 'tools/list') {
      return { jsonrpc: '2.0', id, result: { tools: TOOLS } };
    }
    if (method === 'tools/call') {
      const toolName = params?.name;
      const toolArgs = params?.arguments ?? {};
      const result = await executeTool(toolName, toolArgs);
      return { jsonrpc: '2.0', id, result };
    }
    return {
      jsonrpc: '2.0',
      id,
      error: { code: -32601, message: `Method not found: ${method}` },
    };
  } catch (error) {
    const code = typeof error?.code === 'number' ? error.code : -32000;
    return {
      jsonrpc: '2.0',
      id,
      error: {
        code,
        message: error instanceof Error ? error.message : String(error),
      },
    };
  }
}

function startStdioLoop() {
  const rl = readline.createInterface({
    input: process.stdin,
    crlfDelay: Infinity,
  });
  rl.on('line', async (line) => {
    if (Buffer.byteLength(line) > MAX_RPC_LINE_BYTES) {
      process.stdout.write(`${JSON.stringify({
        jsonrpc: '2.0',
        id: null,
        error: { code: -32600, message: '请求超过大小上限' },
      })}\n`);
      return;
    }
    const trimmed = line.trim();
    if (!trimmed) return;
    let parsed;
    try {
      parsed = JSON.parse(trimmed);
    } catch {
      process.stdout.write(
        `${JSON.stringify({
          jsonrpc: '2.0',
          id: null,
          error: { code: -32700, message: 'Parse error' },
        })}\n`,
      );
      return;
    }
    const reply = await handleRpcMessage(parsed);
    if (reply !== null) {
      process.stdout.write(`${JSON.stringify(reply)}\n`);
    }
  });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  startStdioLoop();
}
