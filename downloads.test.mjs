import test from 'node:test';
import assert from 'node:assert/strict';
import {signedClientDownloads, chooseDownload} from './downloads.mjs';
test('empty',()=>assert.equal(signedClientDownloads([]).windows,null));
