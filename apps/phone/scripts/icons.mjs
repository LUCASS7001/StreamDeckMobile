// Renders the PWA icons (any + maskable) from one SVG. Run: npm run icons
import { Resvg } from "@resvg/resvg-js";
import { writeFileSync } from "node:fs";

const mark = (pad) => {
  const s = 512 - pad * 2;
  const g = s / 2;
  const k = (x, y, lit) => `
    <rect x="${pad + x * g + 18}" y="${pad + y * g + 18}" width="${g - 36}" height="${g - 36}" rx="${g * 0.2}"
      fill="url(#face)" stroke="${lit ? "#5EF2B5" : "rgba(255,255,255,0.14)"}" stroke-width="${lit ? 6 : 3}"/>
    ${lit ? `<circle cx="${pad + x * g + g / 2}" cy="${pad + y * g + g / 2}" r="${g * 0.14}" fill="#5EF2B5"/>` : ""}`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
    <defs>
      <linearGradient id="face" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1A1F1D"/><stop offset="1" stop-color="#0A0C0B"/></linearGradient>
      <radialGradient id="glow" cx="0.72" cy="0.28" r="0.6"><stop offset="0" stop-color="#5EF2B5" stop-opacity="0.35"/><stop offset="1" stop-color="#5EF2B5" stop-opacity="0"/></radialGradient>
    </defs>
    <rect width="512" height="512" fill="#000"/>
    <rect width="512" height="512" fill="url(#glow)"/>
    ${k(0, 0, false)}${k(1, 0, true)}${k(0, 1, false)}${k(1, 1, false)}
  </svg>`;
};

const render = (svg, size, file) => {
  const png = new Resvg(svg, { fitTo: { mode: "width", value: size } }).render().asPng();
  writeFileSync(new URL(`../public/icons/${file}`, import.meta.url), png);
};

render(mark(56), 192, "icon-192.png");
render(mark(56), 512, "icon-512.png");
render(mark(104), 512, "maskable-512.png"); // safe zone for Android's mask
// Source for the desktop app icon (`npx tauri icon` turns it into .ico/.icns/pngs).
const desktop = new Resvg(mark(40), { fitTo: { mode: "width", value: 1024 } }).render().asPng();
writeFileSync(new URL("../../desktop/src-tauri/icons/app-icon.png", import.meta.url), desktop);
console.log("icons written");
