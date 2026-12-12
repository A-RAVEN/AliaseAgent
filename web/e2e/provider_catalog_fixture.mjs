import http from 'node:http';
import fs from 'node:fs';
import { sendFixtureChat } from './provider_catalog_chat.mjs';

const testKey = 'qa-loopback-demo';
const chatModels = [{
  id: 'qa-chat-vision',
  kind: 'chat',
  display_name: 'QA Chat Vision',
  context_window: 32000,
  max_output_tokens: 2048,
  modalities: { input: ['text', 'image'], output: ['text'] },
  supported_reasoning_levels: [{ effort: 'low' }, { effort: 'medium' }, { effort: 'high' }],
  native_endpoints: ['messages'],
}];
const imageModels = [{ id: 'qa-image-catalog', kind: 'image' }];

const png = fs.readFileSync(new URL('../../assets/brand/alias-agent-icon-256.png', import.meta.url)).toString('base64');
const server = http.createServer(async (request, response) => {
  const url = new URL(request.url, 'http://127.0.0.1');
  const authorized = request.headers['x-api-key'] === testKey || request.headers.authorization === `Bearer ${testKey}`;
  const target = url.pathname.replace(/^\/alternate(?=\/v1\/)/, '');
  if (request.method === 'POST' && ['/v1/messages', '/v1/images/generations'].includes(target)) {
    if (!authorized) {
      response.writeHead(401, { 'content-type': 'application/json' })
        .end(JSON.stringify({ error: 'Invalid fixture key' }));
      return;
    }
    if (target === '/v1/messages') {
      try {
        await sendFixtureChat(request, response, chatModels[0].id);
      } catch {
        response.destroy();
      }
      return;
    }
    for await (const _ of request) { /* Drain the fixture image request. */ }
    response.writeHead(200, { 'content-type': 'application/json' })
      .end(JSON.stringify({ data: [{ b64_json: png }] }));
    return;
  }
  const paths = ['/v1/models', '/alternate/v1/models'];
  const status = request.method !== 'GET' || !paths.includes(url.pathname)
    ? 404 : !authorized ? 401 : 200;
  const body = status === 200
    ? { data: url.searchParams.get('kind') === 'image' ? imageModels : chatModels }
    : { error: status === 401 ? 'Invalid fixture key' : 'Unknown fixture endpoint' };
  response.writeHead(status, { 'Content-Type': 'application/json' });
  response.end(JSON.stringify(body));
});
const port = Number(process.argv[2] ?? 0);
if (!Number.isInteger(port) || port < 0 || port > 65535) throw new Error('Fixture port must be an integer in 0..65535');
server.listen(port, '127.0.0.1', () => console.log(`http://127.0.0.1:${server.address().port}`));
