import test from 'node:test';
import assert from 'node:assert/strict';
import { MovementInput } from './input.mjs';

test('nonplaying movement and repeats cannot rearm on start', () => {
  for (const key of ['w', 'ArrowUp', 's', 'ArrowDown']) {
    const input = new MovementInput();
    input.key(key, true, false, false);
    input.key(key, true, true, true);
    assert.equal(input.axis(), 0, key);
    input.key(key, false, false, true);
    input.key(key, true, false, true);
    assert.notEqual(input.axis(), 0, key);
  }
  for (const direction of [-1, 1]) {
    const input = new MovementInput();
    input.pointer(1, direction, true, false);
    assert.equal(input.axis(), 0);
    input.pointer(1, direction, false, true);
    input.pointer(2, direction, true, true);
    assert.equal(input.axis(), direction);
  }
});
test('pointer ownership and independent sources survive unrelated release', () => {
  const input = new MovementInput();
  input.pointer(1, -1, true, true); input.pointer(2, -1, true, true);
  input.pointer(1, -1, false, true); assert.equal(input.axis(), -1);
  input.key('s', true, false, true); assert.equal(input.axis(), 0);
  input.pointer(99, -1, false, true); assert.equal(input.axis(), 0);
  input.pointer(2, -1, false, true); assert.equal(input.axis(), 1);
  input.clear(); assert.equal(input.axis(), 0);
  input.key('s', true, true, true); assert.equal(input.axis(), 0);
});

test('a canceled source never contributes a late step, but canceling another source preserves the tap', () => {
  const input = new MovementInput();
  input.pointer(1, -1, true, true);
  input.cancelPointer(99);
  assert.equal(input.pointerHeld(1), true);
  input.pointer(1, -1, false, true);
  assert.equal(input.stepAxis(), -1);
  assert.equal(input.stepAxis(), 0);
  input.pointer(2, 1, true, true);
  input.cancelPointer(2);
  assert.equal(input.pointerHeld(2), false);
  assert.equal(input.stepAxis(), 0);
});

test('a second key for a held direction does not queue movement after clearing', () => {
  const input = new MovementInput();
  input.key('w', true, false, true);
  assert.equal(input.stepAxis(), -1);
  input.key('ArrowUp', true, false, true);
  input.key('w', false, false, true);
  input.key('ArrowUp', false, false, true);
  assert.equal(input.stepAxis(), 0);
  input.pointer(4, 0, true, true);
  assert.equal(input.pointerHeld(4), false);
});
