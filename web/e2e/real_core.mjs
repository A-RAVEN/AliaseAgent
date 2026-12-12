// 真实无头核心的 e2e 支撑（change `fix-history-tool-card-attribution` 4.1 / 4.2）。
//
// 为什么不用假核心：这两条验收要证明「真实 message.query 分页 + 真实渲染」下的历史
// 加载与事件重载。假核心可以伪造任何数据，钉不住真实分页形状。
//
// 隔离（最高优先级）：
//   - 每个脚本在 ALIASAGENT_TEST_PARENT 或系统临时目录下创建独立 test 根。
//     核心收到已经分配的 ALIASAGENT_DATA_ROOT，配置、数据库、日志和锁都写入该根。
//   - 端口用 `--port 0` 交回 OS 分配（不碰用户正在跑的 16705）；
//   - 进程只由本脚本启动并按 PID 关闭；不按镜像名杀进程。
//
// 数据播种：核心打开临时库后，脚本用 Node 22 的 `node:sqlite` 直写同库
// （只写临时库；核心空闲时 SQLite 允许另一连接写入）。播种的是**产品真实表结构**
// 与 `serializeMessage` 依赖的列形状（sessions/messages/group_members）。
//
// 依赖：Node >= 22.5（`node:sqlite`）。不可用时给出可归因错误，不静默跳过。
import fs from 'node:fs';
import { randomUUID } from 'node:crypto';
import os from 'node:os';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import WebSocket from 'ws';

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const ROOT = path.resolve(HERE, '..');
export const REPO_ROOT = path.resolve(ROOT, '..');
export const DIST = path.resolve(process.env.ALIASAGENT_E2E_WEB_ROOT ?? path.join(ROOT, 'dist'));

export function log(label, value) {
  const text = typeof value === 'string' ? value : JSON.stringify(value);
  console.log(`  [${label}] ${text}`);
}

export function assert(condition, message) {
  if (!condition) throw new Error(message);
}

export async function waitFor(check, message, timeoutMs = 15000, intervalMs = 100) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, intervalMs));
  }
  throw new Error(`等待超时：${message}`);
}

export function findEdge() {
  const candidates = [
    process.env.EDGE_PATH,
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe',
  ].filter(Boolean);
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) return candidate;
  }
  throw new Error('找不到 msedge.exe：设置 EDGE_PATH 环境变量');
}

/** 找 `dart` 可执行文件（PATH 上的 dart.bat 不能直接 spawn，要解析到 dart.exe）。 */
export function findDart() {
  const explicit = process.env.DART_EXE;
  if (explicit && fs.existsSync(explicit)) return explicit;
  const found = spawnSync('where', ['dart'], { encoding: 'utf8' });
  const lines = (found.stdout ?? '')
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
  // `where dart` 在 Flutter SDK 的 bin 下可能命中无扩展名的 unix 启动脚本
  // （`flutter/bin/dart`），它不能直接 spawn；统一解析到 dart-sdk 里的 dart.exe。
  for (const line of lines) {
    const dir = path.dirname(line);
    const candidates = [
      path.join(dir, 'cache', 'dart-sdk', 'bin', 'dart.exe'),
      path.join(dir, 'dart.exe'),
      line,
    ];
    for (const candidate of candidates) {
      if (candidate.toLowerCase().endsWith('.exe') && fs.existsSync(candidate)) {
        return candidate;
      }
    }
  }
  for (const dir of (process.env.PATH ?? '').split(path.delimiter)) {
    for (const candidate of [
      path.join(dir, 'dart.exe'),
      path.join(dir, 'cache', 'dart-sdk', 'bin', 'dart.exe'),
    ]) {
      if (fs.existsSync(candidate)) return candidate;
    }
  }
  throw new Error('找不到 dart.exe：把 Flutter SDK 加进 PATH，或设置 DART_EXE');
}

export function readText(file) {
  try {
    return fs.readFileSync(file, 'utf8');
  } catch {
    return '';
  }
}

function tail(text, maxChars = 4000) {
  return text.length <= maxChars ? text : text.slice(text.length - maxChars);
}

/** 组装一份能让 `config.get` 判 missing=false 的最小配置（不依赖用户真实配置）。 */
export function writeTempConfig(configDir, { port = 0, providerBaseUrl = 'http://127.0.0.1:1' } = {}) {
  fs.mkdirSync(configDir, { recursive: true });
  const configPath = path.join(configDir, 'config.json');
  const config = {
    version: 1,
    providers: {
      'e2e-provider': {
        api_key: 'e2e-fake-key',
        base_url: providerBaseUrl,
      },
    },
    agent_types: {
      general: {
        provider: 'e2e-provider',
        model: 'e2e-model',
        system_prompt: '',
        tools: [],
        max_context_tokens: 100000,
      },
    },
    core: { port },
  };
  fs.writeFileSync(configPath, JSON.stringify(config, null, 2), 'utf8');
  return configPath;
}

/**
 * 在独立 test 环境下起一个真实核心，返回访问地址与隔离路径。
 *
 * 核心的 stdout/stderr 重定向到临时日志文件（不用管道：管道在受限执行环境下会被拒）。
 */
export async function startRealCore({
  tempPrefix = 'aliasagent-e2e-core-',
  startupTimeoutMs = 120000,
  // 临时配置里 provider 的 base_url（默认指向必然连不上的 127.0.0.1:1：真实核心
  // 不需要模型时也不会误连外网）。需要假模型端点的脚本先起端点，再把地址传进来。
  providerBaseUrl = 'http://127.0.0.1:1',
  prepareConfig,
  restartRoot,
  coreCommand,
  retainOnFailure = false,
} = {}) {
  const testParent = process.env.ALIASAGENT_TEST_PARENT ?? os.tmpdir();
  if (!path.isAbsolute(testParent)) throw new Error('Test parent must be absolute');
  const parent = fs.realpathSync.native(testParent);
  for (const name of ['.aliasagent', '.aliasagent-dev']) {
    const candidate = path.join(os.homedir(), name);
    const protectedRoot = fs.existsSync(candidate)
      ? fs.realpathSync.native(candidate)
      : candidate;
    const includes = (outer, inner) => {
      const relative = path.relative(outer, inner);
      return relative === '' || (!path.isAbsolute(relative) &&
        relative !== '..' && !relative.startsWith(`..${path.sep}`));
    };
    if (includes(parent, protectedRoot) || includes(protectedRoot, parent)) {
      throw new Error('Test parent overlaps a persistent data root');
    }
  }
  const launchId = randomUUID();
  const executable = coreCommand?.executable ?? findDart();
  const tempRoot = restartRoot ?? fs.mkdtempSync(path.join(parent, tempPrefix));
  if (path.dirname(tempRoot) !== parent || !path.basename(tempRoot).startsWith(tempPrefix)) {
    throw new Error('Restart root must be an isolated test directory');
  }
  const configDir = path.join(tempRoot, 'data');
  fs.mkdirSync(configDir, { recursive: true });
  const configPath = restartRoot
    ? path.join(configDir, 'config.json')
    : writeTempConfig(configDir, { providerBaseUrl });
  if (!restartRoot) prepareConfig?.(configPath);
  const logPath = path.join(tempRoot, 'core.log');
  const outFd = fs.openSync(logPath, 'w');
  const args = [
    ...(coreCommand ? coreCommand.args ?? [] : ['run', 'bin/alias_agent_core.dart']),
    '--profile',
    'test',
    '--config',
    configPath,
    '--lock',
    path.join(configDir, 'core.lock'),
    '--web-root',
    coreCommand?.webRoot ?? DIST,
    '--port',
    String(coreCommand?.port ?? 0),
  ];
  const child = spawn(executable, args, {
    cwd: coreCommand?.programRoot ?? REPO_ROOT,
    env: {
      ...Object.fromEntries(Object.entries(process.env).filter(([key]) =>
        !/key|token|secret|credential|password|codex_home|^git_config_|^aliasagent_/i.test(key))),
      ALIASAGENT_PROFILE: 'test',
      ALIASAGENT_DATA_ROOT: configDir,
      ALIASAGENT_LAUNCH_ID: launchId,
      ...(coreCommand?.programRoot && { ALIASAGENT_PROGRAM_ROOT: coreCommand.programRoot }),
    },
    stdio: ['ignore', outFd, outFd],
    windowsHide: true,
  });
  fs.closeSync(outFd);

  let spawnError;
  child.on('error', (error) => { spawnError = error; });
  const exited = () => child.exitCode !== null || child.signalCode !== null;
  const removeRun = () => fs.rmSync(tempRoot, {
    recursive: true, force: true, maxRetries: 5, retryDelay: 100,
  });
  const failWithLog = async (reason) => {
    const output = retainOnFailure ? null : tail(readText(logPath));
    if (child.pid && !exited()) {
      child.kill();
      await waitFor(exited, '核心进程被终止', 10000);
    }
    if (retainOnFailure) {
      const error = new Error('Isolated test core did not become ready');
      error.testRoot = tempRoot;
      error.testLogPath = logPath;
      error.testLaunchId = launchId;
      throw error;
    }
    removeRun();
    throw new Error(`${reason}\n--- 核心日志（尾部）---\n${output}`);
  };

  let match = null;
  const deadline = Date.now() + startupTimeoutMs;
  while (Date.now() < deadline) {
    if (spawnError) await failWithLog(`核心启动失败（${spawnError.message}）`);
    if (exited()) {
      await failWithLog(`核心启动即退出（code=${child.exitCode}）`);
    }
    const text = readText(logPath);
    match = /URL:\s+(http:\/\/127\.0\.0\.1:\d+)/.exec(text);
    if (match) break;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  if (!match) await failWithLog(`等待核心回显 URL 超时（${startupTimeoutMs}ms）`);
  const url = match[1];
  const wsUrl = `${url.replace(/^http/, 'ws')}/ws`;
  try {
    const rpc = await Rpc.connect(wsUrl, 3000);
    try {
      const identity = await rpc.request('core.ping', {}, 3000);
      if (identity.ok !== true || identity.service !== 'alias-agent-headless-core' || identity.protocolVersion !== 1 ||
          identity.profile !== 'test' || identity.launchId !== launchId ||
          typeof identity.dataRoot !== 'string' ||
          path.relative(fs.realpathSync.native(configDir), fs.realpathSync.native(identity.dataRoot)) !== '') {
        throw new Error('测试核心身份不符');
      }
    } finally {
      rpc.close();
    }
  } catch (error) {
    await failWithLog(`核心身份验证失败：${error.message}`);
  }
  const dbPath = path.join(configDir, 'aliasagent.db');
  if (!fs.existsSync(dbPath)) await failWithLog('核心没有打开临时数据库');

  const stop = async ({ keepData = false, requestShutdown } = {}) => {
    try {
      const rpc = await Rpc.connect(wsUrl, 3000);
      try {
        const ping = await rpc.request('core.ping');
        if (ping.launchId === launchId && !exited()) {
          if (requestShutdown) await requestShutdown();
          else await rpc.request('core.shutdown');
        }
      } finally {
        rpc.close();
      }
    } catch {
      // 关不掉就走 kill。
    }
    try {
      await waitFor(exited, '核心进程退出', 15000, 100);
    } catch {
      try {
        child.kill('SIGTERM');
      } catch {
        // 已退出。
      }
      await waitFor(exited, '核心进程被终止', 10000, 100);
    }
    if (!keepData) removeRun();
  };

  return { tempRoot, configDir, configPath, dbPath, logPath, url, wsUrl, launchId, child, stop };
}

/** 最小 WS JSON-RPC 客户端（脚本自己触发事件 / 停机用；页面另有一条连接）。 */
export class Rpc {
  constructor(socket) {
    this.socket = socket;
    this.nextId = 1;
    this.pending = new Map();
    this.events = [];
    socket.on('message', (raw) => {
      let message;
      try {
        message = JSON.parse(raw.toString());
      } catch {
        return;
      }
      if (message.method === 'agent.event') {
        this.events.push(message.params);
        return;
      }
      const pending = this.pending.get(message.id);
      if (!pending) return;
      this.pending.delete(message.id);
      if (message.error) pending.reject(new Error(message.error.message));
      else pending.resolve(message.result);
    });
  }

  static async connect(url, timeoutMs = 15000) {
    const socket = new WebSocket(url);
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        socket.terminate();
        reject(new Error(`WS 连接超时：${url}`));
      }, timeoutMs);
      socket.once('open', () => {
        clearTimeout(timer);
        resolve();
      });
      socket.once('error', (error) => {
        clearTimeout(timer);
        reject(error);
      });
    });
    return new Rpc(socket);
  }

  request(method, params = {}, timeoutMs = 15000) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`RPC 超时：${method}`));
      }, timeoutMs);
      this.pending.set(id, {
        resolve: (value) => {
          clearTimeout(timer);
          resolve(value);
        },
        reject: (error) => {
          clearTimeout(timer);
          reject(error);
        },
      });
      this.socket.send(JSON.stringify({ jsonrpc: '2.0', id, method, params }));
    });
  }

  close() {
    try {
      this.socket.close();
    } catch {
      // 已关闭。
    }
  }
}

/** 打开临时库（node:sqlite 是实验特性；缺失时给可归因错误，不跳过）。 */
export async function openTempDb(dbPath) {
  let DatabaseSync;
  try {
    ({ DatabaseSync } = await import('node:sqlite'));
  } catch (error) {
    throw new Error(`本机 Node 缺少 node:sqlite（需要 Node >= 22.5）：${error.message}`);
  }
  const db = new DatabaseSync(dbPath);
  db.exec('PRAGMA busy_timeout = 10000');
  return db;
}

/** 会话行（sessions 表真实列形状；`kind` 决定单聊 / 群聊）。 */
export function insertSessionRow(db, {
  id,
  title,
  kind = 'single',
  agentType = 'general',
  reactionsEnabled = true,
  updatedAt = Date.now(),
}) {
  db.prepare(
    `INSERT INTO sessions (
       id, title, agent_type, parent_session_id, created_at, updated_at,
       tree_version, dirty_since_seq, kind, overrides_json,
       reactions_enabled, max_reaction_rounds, workspace
     ) VALUES (?, ?, ?, NULL, ?, ?, 0, 0, ?, NULL, ?, NULL, NULL)`,
  ).run(id, title, agentType, updatedAt, updatedAt, kind, reactionsEnabled ? 1 : 0);
}

/** 消息行（与 `Message.fromRow` / `serializeMessage` 的真实列一致）。 */
export function insertMessageRow(db, {
  id,
  seq,
  sessionId,
  role,
  content,
  toolCalls = null,
  author = null,
  visibility = 'public',
  createdAt = Date.now(),
}) {
  db.prepare(
    `INSERT INTO messages (
       id, seq, session_id, role, content, tool_calls, thinking_json,
       token_count, output_token_count, attachments, created_at, author, visibility
     ) VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, NULL, NULL, ?, ?, ?)`,
  ).run(
    id,
    seq,
    sessionId,
    role,
    content,
    toolCalls === null ? null : JSON.stringify(toolCalls),
    createdAt,
    author,
    visibility,
  );
}

/** 组成员行（`removed_at` 非空 = 已移除；历史行仍有名字归属）。 */
export function insertMemberRow(db, {
  id,
  groupId,
  name,
  templateName = 'general',
  removedAt = null,
  createdAt = Date.now(),
}) {
  db.prepare(
    `INSERT INTO group_members (
       id, group_session_id, name, template_name, overrides_json, removed_at, created_at
     ) VALUES (?, ?, ?, ?, NULL, ?, ?)`,
  ).run(id, groupId, name, templateName, removedAt, createdAt);
}

/** 事务包装（播种一批行；失败回滚）。 */
export function inTransaction(db, fn) {
  db.exec('BEGIN');
  try {
    fn();
    db.exec('COMMIT');
  } catch (error) {
    try {
      db.exec('ROLLBACK');
    } catch {
      // 回滚失败不掩盖原始错误。
    }
    throw error;
  }
}
