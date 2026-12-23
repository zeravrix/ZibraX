export const PALETTE_THEMES = {
  totoro: { name: 'ZibraX Blue', accent: '#4285f4', darkBg: '#23212c', darkSurface: '#2b2837', darkRaised: '#343042', lightBg: '#f9f9ff', lightSurface: '#ffffff', lightRaised: '#ededf4' },
  monet: { name: 'Sky Azure', accent: '#38bdf8', darkBg: '#0d1219', darkSurface: '#161c24', darkRaised: '#1f2833', lightBg: '#f8faff', lightSurface: '#ffffff', lightRaised: '#eceff5' },
  expressive: { name: 'Lilac', accent: '#c084fc', darkBg: '#140f19', darkSurface: '#1e1724', darkRaised: '#2a2033', lightBg: '#fcf7ff', lightSurface: '#ffffff', lightRaised: '#f1ebf5' },
  miku: { name: 'Teal', accent: '#06b6d4', darkBg: '#0b1213', darkSurface: '#141c1d', darkRaised: '#1d282a', lightBg: '#f5fafa', lightSurface: '#ffffff', lightRaised: '#eaefee' },
  asuka: { name: 'Crimson', accent: '#f87171', darkBg: '#160e0d', darkSurface: '#221715', darkRaised: '#2f201e', lightBg: '#fff8f6', lightSurface: '#ffffff', lightRaised: '#fceae7' },
  mion: { name: 'Emerald', accent: '#34d399', darkBg: '#0d140c', darkSurface: '#172016', darkRaised: '#212d20', lightBg: '#f7fbf1', lightSurface: '#ffffff', lightRaised: '#ecefe6' },
  rikka: { name: 'Lavender', accent: '#a78bfa', darkBg: '#120e18', darkSurface: '#1c1724', darkRaised: '#272133', lightBg: '#fef7ff', lightSurface: '#ffffff', lightRaised: '#f2ecf4' },
  sakura: { name: 'Rose', accent: '#fb7185', darkBg: '#160e12', darkSurface: '#22161b', darkRaised: '#2f2027', lightBg: '#fff8f8', lightSurface: '#ffffff', lightRaised: '#faeaed' },
  mamimi: { name: 'Periwinkle', accent: '#afc6ff', darkBg: '#0e1118', darkSurface: '#161b26', darkRaised: '#212838', lightBg: '#faf8ff', lightSurface: '#ffffff', lightRaised: '#eeedf4' },
  kanade: { name: 'Slate', accent: '#cbd5e1', darkBg: '#101012', darkSurface: '#1b1b1e', darkRaised: '#26262b', lightBg: '#fcf8f9', lightSurface: '#ffffff', lightRaised: '#ebe7e8' },
  itsuka: { name: 'Sunset Orange', accent: '#f97316', darkBg: '#16100a', darkSurface: '#231a12', darkRaised: '#31241a', lightBg: '#fff8f5', lightSurface: '#ffffff', lightRaised: '#fdeae1' },
  amoledvoid: { name: 'Midnight Blue', accent: '#3b82f6', darkBg: '#000000', darkSurface: '#0d0d0d', darkRaised: '#17171a', lightBg: '#f9f9ff', lightSurface: '#ffffff', lightRaised: '#ededf4' },
  highcontrast: { name: 'Monochrome', accent: '#ffffff', darkBg: '#050505', darkSurface: '#141414', darkRaised: '#222222', lightBg: '#ffffff', lightSurface: '#ffffff', lightRaised: '#f0f0f0' },
};

export const THEME_OPTIONS = [
  { id: 'Dark', label: 'Obsidian Dark', desc: 'Default slate atmosphere for dark reading' },
  { id: 'Amoled', label: 'Midnight OLED', desc: 'Pure #000000 pitch black for OLED screens' },
  { id: 'Light', label: 'Porcelain Light', desc: 'Crisp high-contrast daytime brightness' },
  { id: 'Auto', label: 'System Auto', desc: 'Follow OS light or dark appearance automatically' },
];

export function relativeLuminance(hex) {
  const clean = String(hex || '').replace('#', '');
  if (clean.length !== 6) return 0;
  const toLin = (v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  };
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  return 0.2126 * toLin(r) + 0.7152 * toLin(g) + 0.0722 * toLin(b);
}

export function contrastRatio(hexA, hexB) {
  const la = relativeLuminance(hexA);
  const lb = relativeLuminance(hexB);
  const hi = Math.max(la, lb);
  const lo = Math.min(la, lb);
  return (hi + 0.05) / (lo + 0.05);
}

export function pickAccessibleFg(accentHex) {
  const darkFg = '#09090b';
  const lightFg = '#ffffff';
  return contrastRatio(accentHex, darkFg) >= contrastRatio(accentHex, lightFg) ? darkFg : lightFg;
}

export function resolvePaletteAccent(colorThemeKey, resolvedTheme) {
  const key = String(colorThemeKey || 'totoro').toLowerCase();
  const pal = PALETTE_THEMES[key] || PALETTE_THEMES.totoro;
  const hex = key === 'highcontrast' && resolvedTheme === 'light' ? '#111111' : pal.accent;
  return { key, pal, hex, fg: pickAccessibleFg(hex) };
}

export function resolveDisplayTheme(settings, prefersDark = true) {
  const raw = settings?.is_amoled
    ? 'amoled'
    : String(settings?.theme || 'dark').toLowerCase();
  if (raw === 'auto') return prefersDark ? 'dark' : 'light';
  if (raw === 'amoled' || raw === 'light' || raw === 'dark') return raw;
  return 'dark';
}
