import type { ElevationLevel } from './types';

/** Pure crisp inline SVG micro-glyphs (zero emoji) matching Scheme A Victorian elevation ornaments */
export function elevationBadgeSvg(level: ElevationLevel, size = 13): string {
  switch (level) {
    case 'air':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 8.5L8 4L12.5 8.5"/><path d="M3.5 13L8 8.5L12.5 13"/></svg>`;
    case 'high':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="currentColor"><path d="M8 3.2L13.5 11.4L8 9.2L2.5 11.4Z"/></svg>`;
    case 'indoor':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 7.5L8 3L13.5 7.5"/><path d="M4.2 7.2V13H11.8V7.2"/><path d="M6.8 13V10.2C6.8 9.5 7.3 9 8 9C8.7 9 9.2 9.5 9.2 10.2V13"/></svg>`;
    case 'ground':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M2.5 8H13.5"/><circle cx="8" cy="8" r="1.6" fill="currentColor" stroke="none"/></svg>`;
    case 'low':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="currentColor"><path d="M8 12.8L2.5 4.6L8 6.8L13.5 4.6Z"/></svg>`;
    case 'unknown':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M5.6 5.8C5.6 4.4 6.7 3.4 8.1 3.4C9.5 3.4 10.5 4.3 10.5 5.5C10.5 6.7 9.5 7.3 8.6 7.8C8.1 8.1 7.9 8.5 7.9 9.3V9.7"/><circle cx="7.9" cy="12.5" r="1.05" fill="currentColor" stroke="none"/></svg>`;
  }
}
