// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
// Synthetic DOM exercises the portable media implementation with and without frame access.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const source = readFileSync(new URL('../src/controls.rs', import.meta.url), 'utf8');
const script = source.match(/const MEDIA: &str = r"([\s\S]+?)";/)[1];

function media(paused = false) {
    return {
        paused, isConnected: true, ended: false, plays: 0,
        matches: selector => selector === 'video,audio',
        pause() { this.paused = true; },
        async play() { this.paused = false; ++this.plays; },
    };
}

function page(items, frames = []) {
    const listeners = new Set();
    return {
        listeners,
        addEventListener(type, fn) { if (type === 'play') listeners.add(fn); },
        removeEventListener(type, fn) { if (type === 'play') listeners.delete(fn); },
        querySelectorAll: selector => selector === 'iframe' ? frames : items,
    };
}

test('media suspension pairs once and only resumes connected, previously playing elements', () => {
    const playing = media(), paused = media(true), removed = media(), ended = media();
    const nested = media(), added = media();
    const child = page([nested]);
    const document = page([playing, paused, removed, ended], [
        {get contentDocument() { throw new Error('cross-origin'); }},
        {contentDocument: child},
    ]);
    const suspend = runInNewContext(script, {document});
    suspend(true);
    suspend(true);
    assert.equal(document.listeners.size, 1);
    for (const listener of document.listeners) listener({target:added});
    assert([playing, paused, removed, ended, nested, added].every(e => e.paused));
    removed.isConnected = false;
    ended.ended = true;
    suspend(false);
    suspend(false);
    assert.equal(document.listeners.size + child.listeners.size, 0);
    assert.deepEqual([playing, paused, removed, ended, nested, added].map(e => e.plays),
                     [1, 0, 0, 0, 1, 1]);
});
