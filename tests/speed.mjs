import test from 'node:test';
import assert from 'node:assert/strict';
import { SPEED, limitSpeed, heldSpeed, followSpeed, bandPace } from '../web/speed.js';

test('taps have a fixed step, hold delay and safe limits', () => {
  assert.equal(limitSpeed(NaN), 220);
  assert.equal(limitSpeed(217.6), 218);
  for (const t of [0, 16, 100, 250, 280]) {
    assert.equal(heldSpeed(220, 1, t), 230);
    assert.equal(heldSpeed(220, -1, t), 210);
  }
  for (const t of [0, 50, 999, 90000]) {
    assert.equal(heldSpeed(698, 1, t), 700);
    assert.equal(heldSpeed(7, -1, t), 2);
  }
});

test('a hold ramps progressively, has a bounded slope and works equally in both directions', () => {
  const up = ms => heldSpeed(350, 1, ms) - 350;
  let last = up(0);
  for (let ms = 1; ms < 2700; ms++) {
    const n = up(ms);
    assert.equal(heldSpeed(350, -1, ms), 350 - n);
    assert.ok(n >= last && n <= last + 1);
    last = n;
  }
  assert.equal(up(500), 18);
  assert.equal(up(1000), 50);
  assert.equal(up(2000), 183);
  assert.ok(up(750) - up(500) < up(1500) - up(1250));
  assert.equal(up(2500) - up(2000), 75);
});

test('interpolated movement is frame-rate independent, monotone and free of overshoot', () => {
  for (const [from, target] of [[220, 230], [520, 80], [2, 700], [700, 2]]) {
    assert.deepEqual(followSpeed(from, target, 0), {rate:from, area:0});
    const frame = followSpeed(from, target, .2);
    const fraction = (frame.rate - from) / (target - from);
    assert.ok(fraction > .94 && fraction < .96);
    for (const hz of [24, 30, 60, 90, 120, 144, 240]) {
      let rate = from, area = 0;
      for (let i = 0; i < hz/2; i++) {
        const next = followSpeed(rate, target, 1/hz);
        assert.ok(next.rate >= Math.min(rate, target) && next.rate <= Math.max(rate, target));
        assert.ok(next.area > 0);
        area += next.area;
        rate = next.rate;
      }
      const whole = followSpeed(from, target, .5);
      assert.ok(Math.abs(rate - whole.rate) < 1e-8);
      assert.ok(Math.abs(area - whole.area) < 1e-8);
    }
  }
  assert.deepEqual(followSpeed(220, 220, .5), {rate:220, area:110});
  assert.equal(SPEED.step, 10);
});

test('paragraph transitions are continuous and the time remaining tracks the motion', () => {
  // A short title, a dense passage, a short line and then an ordinary block.
  const bands = [
    {y:0, span:146, start:0, part:.105},
    {y:146, span:260, start:.105, part:.535},
    {y:406, span:146, start:.64, part:.12},
    {y:552, span:163, start:.76, part:.24},
  ];
  const pace = y => bandPace(bands, bands.findLastIndex(b => b.y <= y), y, 114);
  assert.equal(pace(0).left, 1);
  assert.equal(pace(715).left, 0);
  for (const {y} of bands.slice(1)) {
    assert.ok(Math.abs(pace(y-.1).scale / pace(y+.1).scale - 1) < .003);
    assert.ok(Math.abs(pace(y-.001).left - pace(y+.001).left) < .00001);
  }
  let prev = 1, seconds = 0;
  for (let j = 0; j < 7150; j++) {
    const {scale, left} = pace((j+.5)/10);
    assert.ok(left < prev && scale > 0);
    seconds += .1/scale;
    assert.ok(Math.abs((prev-left) - .1/scale) < .000001 || j === 0);
    prev = left;
  }
  assert.ok(Math.abs(seconds - 1) < 1e-9);
});

test('short adjacent blocks do not consume time allocated to their neighbours', () => {
  const bands = [
    {y:0, span:2200, start:0, part:.55},
    {y:2200, span:5, start:.55, part:.05},
    {y:2205, span:20, start:.6, part:.4},
  ];
  assert.equal(bandPace(bands,0,1200,80).scale,4000);
  assert.equal(bandPace(bands,1,2202.5,80).scale,100);
  for (const y of [2200,2205]) {
    const i = bands.findIndex(b => b.y===y);
    const a = bandPace(bands,i-1,y,80), b = bandPace(bands,i,y,80);
    assert.ok(Math.abs(a.left - b.left) < 1e-12);
    assert.ok(Math.abs(a.scale - b.scale) < 1e-10);
  }
});
