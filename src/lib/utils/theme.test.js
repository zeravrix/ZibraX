import test from 'node:test';
import assert from 'node:assert/strict';
import {
  PALETTE_THEMES,
  contrastRatio,
  resolvePaletteAccent,
  resolveDisplayTheme,
} from './theme.js';

test('all palettes achieve >= 4.5:1 WCAG text-on-accent contrast in dark, amoled, and light modes', () => {
  for (const key of Object.keys(PALETTE_THEMES)) {
    for (const mode of ['dark', 'amoled', 'light']) {
      const { hex, fg } = resolvePaletteAccent(key, mode);
      const ratio = contrastRatio(hex, fg);
      assert.ok(
        ratio >= 4.5,
        `Palette "${key}" (${mode}) accent=${hex} fg=${fg} contrast=${ratio.toFixed(2)} < 4.5`
      );
    }
  }
});

test('removed duplicate palettes are no longer present in PALETTE_THEMES', () => {
  for (const dead of ['blue', 'purple', 'teal', 'green', 'red', 'orange', 'pink', 'yellow']) {
    assert.equal(PALETTE_THEMES[dead], undefined, `Dead palette "${dead}" should be deleted`);
  }
});

test('resolveDisplayTheme unifies Amoled and migrates legacy is_amoled', () => {
  assert.equal(resolveDisplayTheme({ theme: 'Amoled' }), 'amoled');
  assert.equal(resolveDisplayTheme({ theme: 'Dark', is_amoled: true }), 'amoled');
  assert.equal(resolveDisplayTheme({ theme: 'Auto' }, false), 'light');
  assert.equal(resolveDisplayTheme({ theme: 'Auto' }, true), 'dark');
});
