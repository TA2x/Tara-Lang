const { test } = require('node:test');
const assert = require('node:assert/strict');
const { contributes } = require('../package.json');

// WCAG relative luminance for opaque sRGB colors.
function luminance(hex) {
  assert.match(hex, /^#[0-9a-f]{6}$/i);
  const [r, g, b] = hex.slice(1).match(/../g).map(pair => {
    const c = parseInt(pair, 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

for (const { label, path } of contributes.themes) {
  test(label + ' keeps code readable on normal, active and selected lines', () => {
    const { colors, tokenColors } = require('../' + path);
    const foregrounds = [
      colors['editor.foreground'],
      ...[1, 2, 3].map(i => colors['editorBracketHighlight.foreground' + i]),
      ...tokenColors.map(rule => rule.settings.foreground),
    ];
    for (const key of ['editor.background', 'editor.lineHighlightBackground',
      'editor.selectionBackground', 'editor.inactiveSelectionBackground']) {
      const bg = luminance(colors[key]);
      for (const color of foregrounds) {
        const fg = luminance(color);
        const ratio = (Math.max(fg, bg) + 0.05) / (Math.min(fg, bg) + 0.05);
        assert.ok(ratio >= 4.5, color + ' against ' + key + ' has contrast ' + ratio.toFixed(2));
      }
    }
  });
}
