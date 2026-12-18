// Serves web-form.html for the computer-use form acceptance and records the saved report.
//   node web-server.mjs <out-dir> <instance> <plain|controlled>
// Writes <out-dir>/ready.json {port,url,title} when listening and <out-dir>/result.json on POST /report.
import { createServer } from 'node:http';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const [outArg, instance, mode] = process.argv.slice(2);
if (!outArg || !instance || !['plain', 'controlled'].includes(mode)) {
  console.error('usage: web-server.mjs <out-dir> <instance> <plain|controlled>');
  process.exit(2);
}
const out = resolve(outArg);
mkdirSync(out, { recursive: true });
const page = readFileSync(join(dirname(fileURLToPath(import.meta.url)), 'web-form.html'), 'utf8')
  .replaceAll('__INSTANCE__', instance.replace(/[^\w.-]/g, ''))
  .replaceAll('__MODE__', mode);
const FIELDS = { title: 'string', subtitle: 'string', notes: 'string', priority: 'string', archive: 'boolean' };

const server = createServer(async (request, response) => {
  if (request.method === 'POST' && request.url === '/report') {
    let body = '';
    for await (const chunk of request) {
      body += chunk;
      if (body.length > 4096) { response.writeHead(413).end(); return; }
    }
    try {
      const value = JSON.parse(body);
      for (const [key, type] of Object.entries(FIELDS)) if (typeof value[key] !== type) throw new Error('invalid ' + key);
      writeFileSync(join(out, 'result.json'), JSON.stringify({ ...value, instance }));
      response.end('ok');
    } catch { response.writeHead(400).end(); }
    return;
  }
  if (request.method === 'GET' && (request.url === '/' || request.url.startsWith('/?'))) {
    // The acceptance run waits for this before it starts the agent, so the window exists and is titled.
    if (!request.url.includes('selftest')) writeFileSync(join(out, 'loaded.json'), '{}');
    response.setHeader('content-type', 'text/html; charset=utf-8');
    response.setHeader('cache-control', 'no-store');
    response.end(page);
    return;
  }
  response.writeHead(404).end();
});
server.listen(0, '127.0.0.1', () => {
  const { port } = server.address();
  writeFileSync(join(out, 'ready.json'), JSON.stringify({ port, url: `http://127.0.0.1:${port}/`, title: `dog.codes Web Form Fixture - ${instance}`, instance, mode }));
});
