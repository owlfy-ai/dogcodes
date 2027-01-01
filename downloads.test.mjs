import test from 'node:test';
import assert from 'node:assert/strict';
import {signedClientDownloads, chooseDownload} from './downloads.mjs';
test('empty',()=>assert.equal(signedClientDownloads([]).windows,null));
test('DC01 chooseDownload falls back to macArm when os is mac, macArch is intel, and macIntel is missing', () => {
  const macArm = 'https://example.com/mac-arm.dmg';
  const downloads = { macArm, macIntel: null, windows: 'https://example.com/windows.exe' };
  assert.equal(chooseDownload(downloads, { os: 'mac', macArch: 'intel' }), macArm);
});
test('DC01 chooseDownload returns null when Mac packages are missing for intel and arm', () => {
  for (const macArch of ['intel', 'arm']) {
    assert.equal(chooseDownload({}, { os: 'mac', macArch }), null);
  }
});
