import { WallpaperId } from '../types/wallpaper';

/**
 * Generates crisp offline SVG artwork data-URIs for each of the 10 environments
 * so the gallery loads instantaneously with zero external network dependencies.
 */
export function getWallpaperThumbnail(id: WallpaperId): string {
  const artwork: Record<WallpaperId, string> = {
    'cyberpunk-city': `
      <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#050819"/><stop offset="55%" stop-color="#1b1140"/><stop offset="100%" stop-color="#04293a"/></linearGradient></defs>
      <rect width="480" height="270" fill="url(#g)"/>
      <rect x="28" y="65" width="54" height="175" fill="#0d1430"/><rect x="92" y="34" width="66" height="206" fill="#091026"/>
      <rect x="330" y="46" width="62" height="194" fill="#0b122b"/><rect x="402" y="78" width="54" height="162" fill="#0d1430"/>
      <line x1="0" y1="226" x2="480" y2="226" stroke="#00f0ff" stroke-width="2" opacity="0.65"/>
      <rect x="168" y="96" width="62" height="22" rx="4" fill="#00f0ff" opacity="0.72"/>
      <rect x="256" y="128" width="56" height="18" rx="4" fill="#ff2bd6" opacity="0.72"/>
      <line x1="120" y1="168" x2="360" y2="168" stroke="#38bdf8" stroke-width="3" opacity="0.55"/>
      <line x1="180" y1="194" x2="430" y2="194" stroke="#ff2bd6" stroke-width="2.5" opacity="0.5"/>`,
    'floating-island': `
      <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#122d4f"/><stop offset="100%" stop-color="#205b6d"/></linearGradient></defs>
      <rect width="480" height="270" fill="url(#g)"/>
      <circle cx="370" cy="64" r="34" fill="#fde68a" opacity="0.55"/>
      <polygon points="150,128 330,128 242,226" fill="#524a59"/>
      <ellipse cx="240" cy="128" rx="92" ry="18" fill="#34d399"/>
      <rect x="252" y="132" width="16" height="118" fill="#bae6fd" opacity="0.78"/>
      <circle cx="196" cy="98" r="22" fill="#10b981"/><circle cx="290" cy="100" r="19" fill="#22d3ee"/>
      <ellipse cx="92" cy="166" rx="44" ry="12" fill="#e2e8f0" opacity="0.45"/>
      <ellipse cx="388" cy="184" rx="52" ry="13" fill="#e2e8f0" opacity="0.45"/>`,
    'liquid-chrome': `
      <defs><radialGradient id="c" cx="42%" cy="38%" r="55%"><stop offset="0%" stop-color="#f8fafc"/><stop offset="45%" stop-color="#60a5fa"/><stop offset="78%" stop-color="#a855f7"/><stop offset="100%" stop-color="#0a0d1a"/></radialGradient></defs>
      <rect width="480" height="270" fill="#05070f"/>
      <circle cx="240" cy="136" r="78" fill="url(#c)"/>
      <circle cx="132" cy="102" r="18" fill="url(#c)"/><circle cx="352" cy="168" r="24" fill="url(#c)"/>
      <ellipse cx="240" cy="232" rx="145" ry="12" fill="#38bdf8" opacity="0.14"/>`,
    'deep-space': `
      <defs><radialGradient id="n" cx="65%" cy="45%" r="65%"><stop offset="0%" stop-color="#3b82f6" stop-opacity="0.45"/><stop offset="60%" stop-color="#6d28d9" stop-opacity="0.22"/><stop offset="100%" stop-color="#02040a"/></radialGradient></defs>
      <rect width="480" height="270" fill="#02040a"/><rect width="480" height="270" fill="url(#n)"/>
      <ellipse cx="240" cy="142" rx="158" ry="30" fill="none" stroke="#c4b5fd" stroke-width="10" opacity="0.5" transform="rotate(-14 240 142)"/>
      <circle cx="240" cy="138" r="56" fill="#38bdf8"/><circle cx="256" cy="128" r="56" fill="#06162e" opacity="0.4"/>
      <circle cx="90" cy="60" r="2" fill="#fff"/><circle cx="400" cy="80" r="2" fill="#fff"/><circle cx="145" cy="210" r="1.8" fill="#bae6fd"/><circle cx="370" cy="215" r="1.8" fill="#c4b5fd"/>`,
    'japanese-dream': `
      <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#090c1f"/><stop offset="62%" stop-color="#291432"/><stop offset="100%" stop-color="#0c1528"/></linearGradient></defs>
      <rect width="480" height="270" fill="url(#g)"/>
      <circle cx="240" cy="96" r="52" fill="#fef3c7" opacity="0.92"/>
      <rect x="0" y="182" width="480" height="88" fill="#0a162b"/>
      <rect x="190" y="114" width="12" height="84" fill="#dc2626"/><rect x="278" y="114" width="12" height="84" fill="#dc2626"/>
      <rect x="168" y="108" width="144" height="12" fill="#dc2626"/><rect x="180" y="130" width="120" height="9" fill="#b91c1c"/>
      <circle cx="72" cy="92" r="48" fill="#f472b6" opacity="0.65"/><circle cx="412" cy="96" r="44" fill="#f9a8d4" opacity="0.65"/>`,
    'digital-dimension': `
      <rect width="480" height="270" fill="#040510"/>
      <g fill="none" stroke-width="2.2">
        <polygon points="240,26 350,86 350,184 240,244 130,184 130,86" stroke="#00f0ff" opacity="0.72"/>
        <polygon points="240,56 320,100 320,170 240,214 160,170 160,100" stroke="#a855f7" opacity="0.82"/>
        <polygon points="240,86 290,114 290,156 240,184 190,156 190,114" stroke="#38bdf8" opacity="0.9"/>
      </g>
      <circle cx="240" cy="135" r="14" fill="#00f0ff" opacity="0.6"/>`,
    'deep-ocean': `
      <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#05425f"/><stop offset="100%" stop-color="#021121"/></linearGradient></defs>
      <rect width="480" height="270" fill="url(#g)"/>
      <polygon points="150,0 220,0 130,270 60,270" fill="#67e8f9" opacity="0.1"/>
      <polygon points="290,0 350,0 270,270 200,270" fill="#67e8f9" opacity="0.09"/>
      <path d="M190,130 A48,42 0 0,1 286,130 Z" fill="#22d3ee" opacity="0.8"/>
      <path d="M210,130 Q204,170 218,200 M238,130 Q248,175 234,210 M266,130 Q260,172 274,200" stroke="#a5f3fc" stroke-width="3" fill="none" opacity="0.65"/>`,
    'minimalist-mountains': `
      <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#172d4d"/><stop offset="100%" stop-color="#3c5a78"/></linearGradient></defs>
      <rect width="480" height="270" fill="url(#g)"/>
      <circle cx="310" cy="78" r="32" fill="#fde68a" opacity="0.85"/>
      <polygon points="0,196 125,94 250,196" fill="#334155"/><polygon points="145,196 290,74 445,196" fill="#1e293b"/>
      <polygon points="295,196 410,118 480,196" fill="#0f172a"/><rect x="0" y="196" width="480" height="74" fill="#091628"/>`,
    'orbital-machine': `
      <rect width="480" height="270" fill="#040710"/>
      <circle cx="240" cy="135" r="38" fill="#38bdf8" opacity="0.9"/>
      <circle cx="240" cy="135" r="56" fill="none" stroke="#38bdf8" stroke-width="2" opacity="0.35"/>
      <ellipse cx="240" cy="135" rx="92" ry="30" fill="none" stroke="#94a3b8" stroke-width="7" transform="rotate(24 240 135)"/>
      <ellipse cx="240" cy="135" rx="112" ry="36" fill="none" stroke="#cbd5e1" stroke-width="5" transform="rotate(-32 240 135)"/>`,
    'cosmic-tree': `
      <defs><radialGradient id="c" cx="50%" cy="42%" r="60%"><stop offset="0%" stop-color="#38bdf8" stop-opacity="0.45"/><stop offset="55%" stop-color="#6d28d9" stop-opacity="0.28"/><stop offset="100%" stop-color="#040412"/></radialGradient></defs>
      <rect width="480" height="270" fill="#040412"/><rect width="480" height="270" fill="url(#c)"/>
      <polygon points="168,188 312,188 240,248" fill="#1e1b4b"/>
      <rect x="228" y="118" width="24" height="74" fill="#e2e8f0" rx="6"/>
      <circle cx="240" cy="96" r="52" fill="#38bdf8" opacity="0.65"/>
      <circle cx="196" cy="112" r="30" fill="#7dd3fc" opacity="0.6"/><circle cx="286" cy="110" r="30" fill="#c084fc" opacity="0.6"/>`,
  };

  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 270">${artwork[id]}</svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}
