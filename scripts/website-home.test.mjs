import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { AGENTS } from '../website/agents.mjs';

const root = new URL('../', import.meta.url);
const site = new URL('website/', root);
const html = readFileSync(new URL('index.html', site), 'utf8');
const locales = readdirSync(new URL('i18n/', site))
  .filter(file => file.endsWith('.js')).map(file => file.slice(0, -3));

test('the homepage has complete translations and working local anchors', async () => {
  const keys = new Set(Array.from(html.matchAll(/data-i18n(?:-html|-alt)?="([^"]+)"/g), m => m[1]));
  const ids = Array.from(html.matchAll(/\bid="([^"]+)"/g), m => m[1]);
  assert.equal(new Set(ids).size, ids.length);
  for (const [, id] of html.matchAll(/href="#([^"]+)"/g)) assert.ok(ids.includes(id), id);
  for (const locale of locales) {
    const { default: pack } = await import(new URL(`i18n/${locale}.js`, site));
    for (const key of [...keys, 'meta.title', 'meta.desc']) assert.ok(pack.ui[key], `${locale} · ${key}`);
    assert.ok(pack.ui['home.agents'].includes(String(AGENTS.length)), locale);
  }
  assert.ok(html.includes(`>${AGENTS.length} coding agents<`));
});

test('all README badges, integration tables and local images match the website', () => {
  const providers = new Map(AGENTS.map(([name, icon, url]) => {
    assert.ok(existsSync(new URL('assets/agents/' + icon, site)), icon);
    return [name, url];
  }));
  assert.equal(providers.size, AGENTS.length);
  for (const file of ['README.md', ...locales.map(locale => `.github/i18n/README.${locale}.md`)]) {
    const path = new URL(file, root);
    const page = readFileSync(path, 'utf8');
    const badges = Array.from(page.matchAll(/<a href="([^"]+)"><img src="[^"]+\/agents\/[^"]+" alt="([^"]+)"/g), m => [m[2], m[1]]);
    assert.equal(badges.length, providers.size, file);
    assert.deepEqual(new Map(badges), providers, file);
    const table = page.split('### ').find(section => section.includes('app-server'));
    const drivers = table.split('\n').filter(line => line.startsWith('| ')).slice(2);
    assert.deepEqual(drivers.map(row => row.split('|')[1].trim().split(' / ')[0]).sort(), [...providers.keys()].sort(), file);
    for (const [, image] of page.matchAll(/(?:<img src="|!\[[^\]]*\]\()([^")]+)/g)) {
      assert.ok(existsSync(new URL(image, path)), `${file} · ${image}`);
    }
  }
});
