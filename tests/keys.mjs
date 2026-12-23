import test from 'node:test';
import assert from 'node:assert/strict';
import {
  actions, defaults, describe, keyboardEvent, keyToken, label,
  loadKeys, resolveKey, validKey,
} from '../web/keys.js';

const physical = (code, extra = {}) => keyToken({ code, ...extra });

test('every default binding is unique, allowed, displayed and resolves to one action', () => {
  const keys = defaults();
  assert.equal(new Set(Object.values(keys)).size, Object.keys(actions).length);
  for (const [name, token] of Object.entries(keys)) {
    const shiftKey = token.startsWith('Shift+');
    assert.equal(validKey(token), true, name);
    assert.equal(physical(token.split('+').at(-1), { shiftKey }), token);
    assert.equal(resolveKey(keys, token), name);
    assert.ok(describe(keys, name).includes(label(token)));
  }
});

test('top-row zero, standalone Insert and numeric keypad never share a shortcut', () => {
  const keys = defaults();
  for (const key of ['0', 'Insert']) {
    assert.equal(resolveKey(keys, physical('Numpad0', { key })), 'toggle');
  }
  assert.equal(resolveKey(keys, physical('Insert')), null);
  assert.equal(resolveKey(keys, physical('Digit0')), null);
  assert.equal(resolveKey(keys, physical('Equal', { shiftKey: true })), 'faster');
  assert.equal(resolveKey(keys, physical('Slash', { shiftKey: true })), 'help');
  assert.equal(resolveKey(keys, physical('F11', { shiftKey: true })), 'screenFull');
  assert.equal(resolveKey(keys, physical('F11')), 'full');
});

test('composition and system chords are ignored by the player', () => {
  for (const mode of ['ctrlKey','metaKey','altKey','isComposing']) {
    for (const code of ['Space','KeyE','F11','Numpad0','Slash']) {
      assert.equal(physical(code,{[mode]:true}), '');
    }
  }
  assert.equal(physical('KeyS',{keyCode:229}), '');
  assert.equal(keyboardEvent({code:'Escape',key:'Escape'}).escape,true);
  assert.equal(keyboardEvent({code:'Escape',key:'Escape',ctrlKey:true}).escape,false);
  assert.equal(keyboardEvent({code:'Escape',key:'Escape',isComposing:true}).escape,false);
  assert.equal(keyboardEvent({code:'Escape',key:'Escape',keyCode:229}).escape,false);
});

test('legacy or broken settings cannot create two simultaneous actions', () => {
  for (const key of ['Escape','Numpad0','NumpadAdd','NumpadSubtract','Home','Control+KeyM','Shift+F10','Shift+Slash','Shift+Equal']) {
    assert.equal(validKey(key),false,key);
  }
  assert.deepEqual(loadKeys({toggle:'KeyE'}), defaults());
  assert.deepEqual(loadKeys({toggle:'Numpad0'}), defaults());
  const custom=loadKeys({toggle:'KeyP',mirror:'Shift+KeyM'});
  assert.equal(resolveKey(custom,'KeyP'),'toggle');
  assert.equal(resolveKey(custom,'Numpad0'),'toggle');
  assert.equal(resolveKey(custom,'Space'),null);
  assert.equal(resolveKey(custom,'Shift+KeyM'),'mirror');
  assert.equal(resolveKey(custom,'KeyM'),null);
  assert.equal(resolveKey(custom,'Home'),'reset');
});
