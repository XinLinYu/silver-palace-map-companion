import type { ElevationLevel, MarkerRecord } from '../types';
import type { ResolvedLocale } from './types';

type TriText = Record<ResolvedLocale, string>;

export const DISTRICT_GLOSSARY: Record<string, TriText> = {
  首冠区: { 'zh-CN': '首冠区', 'zh-TW': '首冠區', 'en-US': 'First Crown' },
  金融区: { 'zh-CN': '金融区', 'zh-TW': '金融區', 'en-US': 'Finance Quarter' },
  公司分部: { 'zh-CN': '公司分部', 'zh-TW': '公司分部', 'en-US': 'UMI Branch Quarter' },
  中心环塔: { 'zh-CN': '中心环塔', 'zh-TW': '中心環塔', 'en-US': 'Central Toroid' },
  哨区: { 'zh-CN': '哨区', 'zh-TW': '哨區', 'en-US': 'Sentinel' },
  桥前区: { 'zh-CN': '桥前区', 'zh-TW': '橋前區', 'en-US': 'Bridgehead' },
  丰草区: { 'zh-CN': '丰草区', 'zh-TW': '豐草區', 'en-US': 'Meadow' },
  临河区: { 'zh-CN': '临河区', 'zh-TW': '臨河區', 'en-US': 'Riverside' },
  福荣区: { 'zh-CN': '福荣区', 'zh-TW': '福榮區', 'en-US': 'Felix' },
  教堂北区: { 'zh-CN': '教堂北区', 'zh-TW': '教堂北區', 'en-US': 'North Church Quarter' },
  教堂南区: { 'zh-CN': '教堂南区', 'zh-TW': '教堂南區', 'en-US': 'South Church Quarter' },
  布客区: { 'zh-CN': '布客区', 'zh-TW': '布客區', 'en-US': 'Boutique' },
  白银之城: { 'zh-CN': '白银之城', 'zh-TW': '白銀之城', 'en-US': 'Silver Palace' },
};

export const CATEGORY_GLOSSARY: Record<string, TriText> = {
  chest: { 'zh-CN': '宝箱', 'zh-TW': '寶箱', 'en-US': 'Chests' },
  explore: { 'zh-CN': '探索', 'zh-TW': '探索', 'en-US': 'Exploration' },
  errand: { 'zh-CN': '市民差事', 'zh-TW': '市民差事', 'en-US': 'Citizen Errands' },
  anecdote: { 'zh-CN': '轶闻任务', 'zh-TW': '軼聞任務', 'en-US': 'Anecdotes' },
  gather: { 'zh-CN': '采集物', 'zh-TW': '採集物', 'en-US': 'Materials' },
  collect: { 'zh-CN': '收藏品', 'zh-TW': '收藏品', 'en-US': 'Collectibles' },
};

export const ITEM_GLOSSARY: Record<string, TriText> = {
  chest_white: { 'zh-CN': '基础宝箱', 'zh-TW': '基礎寶箱', 'en-US': 'Basic Chest' },
  Chest_Medium: { 'zh-CN': '精工宝箱', 'zh-TW': '精工寶箱', 'en-US': 'Exquisite Chest' },
  chest_gold: { 'zh-CN': '珍藏宝箱', 'zh-TW': '珍藏寶箱', 'en-US': 'Precious Chest' },
  chest_safe: { 'zh-CN': '保险箱 / 觅闻锁箱', 'zh-TW': '保險箱 / 覓聞鎖箱', 'en-US': 'Safe / Lockbox' },
  MailBox: { 'zh-CN': '邮筒', 'zh-TW': '郵筒', 'en-US': 'Mailbox' },
  chest_sky: { 'zh-CN': '节庆宝箱', 'zh-TW': '節慶寶箱', 'en-US': 'Festive Sky Chest' },

  explore_boss: { 'zh-CN': '对决强敌', 'zh-TW': '對決強敵', 'en-US': 'Elite Duel' },
  explore_pin: { 'zh-CN': '思维图钉', 'zh-TW': '思維圖釘', 'en-US': 'Mind Pin' },
  explore_danger: { 'zh-CN': '清理危险区域', 'zh-TW': '清理危險區域', 'en-US': 'Clear Danger Zone' },
  explore_suspect: { 'zh-CN': '调查可疑区域', 'zh-TW': '調查可疑區域', 'en-US': 'Investigate Area' },
  explore_rescue: { 'zh-CN': '人质解救', 'zh-TW': '人質解救', 'en-US': 'Hostage Rescue' },
  explore_nightmare: { 'zh-CN': '集群噩梦', 'zh-TW': '集群噩夢', 'en-US': 'Cluster Nightmare' },
  explore_crisis: { 'zh-CN': '危机平定', 'zh-TW': '危機平定', 'en-US': 'Crisis Pacification' },
  explore_erosion: { 'zh-CN': '侵蚀之潮', 'zh-TW': '侵蝕之潮', 'en-US': 'Tide of Erosion' },
  explore_grid: { 'zh-CN': '关闭故障电网', 'zh-TW': '關閉故障電網', 'en-US': 'Disable Faulty Grid' },
  explore_scene: { 'zh-CN': '重现街景', 'zh-TW': '重現街景', 'en-US': 'Reconstruct Scene' },
  explore_repair: { 'zh-CN': '古迹修复', 'zh-TW': '古蹟修復', 'en-US': 'Relic Restoration' },
  explore_wallgame: { 'zh-CN': '墙壁上的游戏', 'zh-TW': '牆壁上的遊戲', 'en-US': 'Wall Puzzle' },
  explore_restart: { 'zh-CN': '重启极锥', 'zh-TW': '重啟極錐', 'en-US': 'Restart Pylon' },
  explore_calibrate: { 'zh-CN': '校准故障灯具', 'zh-TW': '校準故障燈具', 'en-US': 'Calibrate Lamp' },
  explore_cat: { 'zh-CN': '猫咪出逃', 'zh-TW': '貓咪出逃', 'en-US': 'Runaway Cat' },
  explore_cell: { 'zh-CN': '捕捉失控电胞', 'zh-TW': '捕捉失控電胞', 'en-US': 'Capture Rogue Cell' },
  explore_LostPackage: { 'zh-CN': '迷失包裹', 'zh-TW': '迷失包裹', 'en-US': 'Lost Package' },
  explore_rumor: { 'zh-CN': '坊间流言', 'zh-TW': '坊間流言', 'en-US': 'Street Rumor' },
  explore_doorlock: { 'zh-CN': '打开误锁电门', 'zh-TW': '打開誤鎖電門', 'en-US': 'Unlock Power Gate' },

  errand_talk: { 'zh-CN': '人物对话', 'zh-TW': '人物對話', 'en-US': 'NPC Dialogue' },
  errand_arrival: { 'zh-CN': '到达地点', 'zh-TW': '到達地點', 'en-US': 'Reach Location' },
  errand_follow: { 'zh-CN': '后续任务', 'zh-TW': '後續任務', 'en-US': 'Follow-up Task' },

  anecdote_talk: { 'zh-CN': '人物对话', 'zh-TW': '人物對話', 'en-US': 'NPC Dialogue' },
  anecdote_arrival: { 'zh-CN': '到达地点', 'zh-TW': '到達地點', 'en-US': 'Reach Location' },
  anecdote_guide: { 'zh-CN': '地面引导', 'zh-TW': '地面引導', 'en-US': 'Ground Clue' },

  gather_whitesand: { 'zh-CN': '可回收白砂', 'zh-TW': '可回收白砂', 'en-US': 'Recyclable White Sand' },
  gather_snail: { 'zh-CN': '小罐螺', 'zh-TW': '小罐螺', 'en-US': 'Potted Snail' },
  gather_electrocore: { 'zh-CN': '短效电激核心', 'zh-TW': '短效電激核心', 'en-US': 'Transient Electro Core' },
  gather_mistletoe: { 'zh-CN': '金枝槲寄生', 'zh-TW': '金枝槲寄生', 'en-US': 'Golden Mistletoe' },

  gather_paper: { 'zh-CN': '纸页收藏品', 'zh-TW': '紙頁收藏品', 'en-US': 'Paper Collectible' },
  gather_painting: { 'zh-CN': '画作', 'zh-TW': '畫作', 'en-US': 'Painting' },
  gather_phonograph: { 'zh-CN': '磁声素', 'zh-TW': '磁聲素', 'en-US': 'Phonograph Record' },
  gather_notice: { 'zh-CN': '张贴物·公告', 'zh-TW': '張貼物·公告', 'en-US': 'Posted Notice' },
  collect_special: { 'zh-CN': '特殊收藏品', 'zh-TW': '特殊收藏品', 'en-US': 'Special Collectible' },
  catalog_book: { 'zh-CN': '典籍馆藏', 'zh-TW': '典籍館藏', 'en-US': 'Archival Codex' },
  catalog_story: { 'zh-CN': '街谈巷议', 'zh-TW': '街談巷議', 'en-US': 'Street Tales' },
};

export const SEWER_SCENE_GLOSSARY: Record<string, TriText> = {
  current_indoor_116: {
    'zh-CN': '中心环塔·下水道',
    'zh-TW': '中心環塔·下水道',
    'en-US': 'Central Toroid · Sewers',
  },
  current_indoor_117: {
    'zh-CN': '教堂南区·下水道',
    'zh-TW': '教堂南區·下水道',
    'en-US': 'South Church Quarter · Sewers',
  },
  current_indoor_118: {
    'zh-CN': '教堂北区·下水道',
    'zh-TW': '教堂北區·下水道',
    'en-US': 'North Church Quarter · Sewers',
  },
  current_indoor_119: {
    'zh-CN': '丰草区·下水道',
    'zh-TW': '豐草區·下水道',
    'en-US': 'Meadow · Sewers',
  },
};

export const FLOOR_LABEL_GLOSSARY: Record<string, TriText> = {
  地下一层: { 'zh-CN': '地下一层', 'zh-TW': '地下一層', 'en-US': 'B1' },
  地下二层: { 'zh-CN': '地下二层', 'zh-TW': '地下二層', 'en-US': 'B2' },
  地下三层: { 'zh-CN': '地下三层', 'zh-TW': '地下三層', 'en-US': 'B3' },
  地下四层: { 'zh-CN': '地下四层', 'zh-TW': '地下四層', 'en-US': 'B4' },
};

export const DEFERRED_REASON_GLOSSARY: Record<string, TriText> = {
  缺前置: { 'zh-CN': '缺前置', 'zh-TW': '缺前置', 'en-US': 'Needs Prereq' },
  等时间: { 'zh-CN': '等时间', 'zh-TW': '等時間', 'en-US': 'Time-gated' },
  找不到: { 'zh-CN': '找不到', 'zh-TW': '找不到', 'en-US': 'Hard to Find' },
  打不过: { 'zh-CN': '打不过', 'zh-TW': '打不過', 'en-US': 'Too Strong' },
};

export const OBJECTIVE_GLOSSARY: Record<string, TriText> = {
  'challenge.rescue': {
    'zh-CN': '挑战目标：营救人质',
    'zh-TW': '挑戰目標：營救人質',
    'en-US': 'Objective: Rescue Hostages',
  },
  'challenge.clear': {
    'zh-CN': '挑战目标：肃清威胁',
    'zh-TW': '挑戰目標：肅清威脅',
    'en-US': 'Objective: Clear Threats',
  },
  'challenge.exercise': {
    'zh-CN': '挑战目标：实战演练',
    'zh-TW': '挑戰目標：實戰演練',
    'en-US': 'Objective: Combat Drill',
  },
  'challenge.stealth': {
    'zh-CN': '挑战目标：潜行行动',
    'zh-TW': '挑戰目標：潛行行動',
    'en-US': 'Objective: Stealth Op',
  },
  'challenge.light': {
    'zh-CN': '挑战目标：光影机关',
    'zh-TW': '挑戰目標：光影機關',
    'en-US': 'Objective: Light Mechanism',
  },
  'challenge.stone': {
    'zh-CN': '挑战目标：石碑机关',
    'zh-TW': '挑戰目標：石碑機關',
    'en-US': 'Objective: Stone Tablet',
  },
  'challenge.cross': {
    'zh-CN': '挑战目标：越障挑战',
    'zh-TW': '挑戰目標：越障挑戰',
    'en-US': 'Objective: Parkour Challenge',
  },
  'challenge.cell': {
    'zh-CN': '挑战目标：牢笼解救',
    'zh-TW': '挑戰目標：牢籠解救',
    'en-US': 'Objective: Free Captives',
  },
  'challenge.restore': {
    'zh-CN': '挑战目标：修复设施',
    'zh-TW': '挑戰目標：修復設施',
    'en-US': 'Objective: Restore Facility',
  },
};

export const ELEVATION_SHORT_GLOSSARY: Record<ElevationLevel, TriText> = {
  air: { 'zh-CN': '空中', 'zh-TW': '空中', 'en-US': 'Air' },
  high: { 'zh-CN': '高处', 'zh-TW': '高處', 'en-US': 'High' },
  indoor: { 'zh-CN': '室内', 'zh-TW': '室內', 'en-US': 'Indoor' },
  ground: { 'zh-CN': '平层', 'zh-TW': '平層', 'en-US': 'Ground' },
  low: { 'zh-CN': '低处', 'zh-TW': '低處', 'en-US': 'Low' },
  unknown: { 'zh-CN': '存疑', 'zh-TW': '存疑', 'en-US': 'Unsure' },
};

export const ELEVATION_DETAIL_SURFACE_GLOSSARY: Record<ElevationLevel, TriText> = {
  air: { 'zh-CN': '半空悬空', 'zh-TW': '半空懸空', 'en-US': 'Mid-air / Floating' },
  high: { 'zh-CN': '高处露天', 'zh-TW': '高處露天', 'en-US': 'Rooftop / High' },
  indoor: { 'zh-CN': '建筑室内', 'zh-TW': '建築室內', 'en-US': 'Inside Building' },
  ground: { 'zh-CN': '街面平层', 'zh-TW': '街面平層', 'en-US': 'Street Level' },
  low: { 'zh-CN': '低处下沉', 'zh-TW': '低處下沉', 'en-US': 'Sunken / Lower' },
  unknown: { 'zh-CN': '高度待核实', 'zh-TW': '高度待核實', 'en-US': 'Elevation Unverified' },
};

export const ELEVATION_DETAIL_SEWER_GLOSSARY: Record<ElevationLevel, TriText> = {
  air: { 'zh-CN': '高空悬吊', 'zh-TW': '高空懸吊', 'en-US': 'Hanging High' },
  high: { 'zh-CN': '上层平台', 'zh-TW': '上層平台', 'en-US': 'Upper Platform' },
  indoor: { 'zh-CN': '独立密室', 'zh-TW': '獨立密室', 'en-US': 'Side Chamber' },
  ground: { 'zh-CN': '本层平地', 'zh-TW': '本層平地', 'en-US': 'Current Level' },
  low: { 'zh-CN': '下层水渠', 'zh-TW': '下層水渠', 'en-US': 'Lower Canal' },
  unknown: { 'zh-CN': '高度待核实', 'zh-TW': '高度待核實', 'en-US': 'Elevation Unverified' },
};

export const DIRECTION_SECTOR_GLOSSARY: readonly TriText[] = [
  { 'zh-CN': '正前', 'zh-TW': '正前', 'en-US': 'Ahead' },
  { 'zh-CN': '右前', 'zh-TW': '右前', 'en-US': 'F-Right' },
  { 'zh-CN': '正右', 'zh-TW': '正右', 'en-US': 'Right' },
  { 'zh-CN': '右后', 'zh-TW': '右後', 'en-US': 'B-Right' },
  { 'zh-CN': '正后', 'zh-TW': '正後', 'en-US': 'Behind' },
  { 'zh-CN': '左后', 'zh-TW': '左後', 'en-US': 'B-Left' },
  { 'zh-CN': '正左', 'zh-TW': '正左', 'en-US': 'Left' },
  { 'zh-CN': '左前', 'zh-TW': '左前', 'en-US': 'F-Left' },
];

export const DISTANCE_TIER_GLOSSARY: Record<string, TriText> = {
  in_room: { 'zh-CN': '室内附近', 'zh-TW': '室內附近', 'en-US': 'Nearby Indoors' },
  right_here: { 'zh-CN': '就在附近', 'zh-TW': '就在附近', 'en-US': 'Right Here' },
  very_close: { 'zh-CN': '极近', 'zh-TW': '極近', 'en-US': 'Very Close' },
  close: { 'zh-CN': '很近', 'zh-TW': '很近', 'en-US': 'Close' },
  nearby: { 'zh-CN': '附近', 'zh-TW': '附近', 'en-US': 'Nearby' },
};

export function localizeDistrict(name: string, locale: ResolvedLocale): string {
  const trimmed = name.trim();
  if (!trimmed) return trimmed;
  if (DISTRICT_GLOSSARY[trimmed]) {
    return DISTRICT_GLOSSARY[trimmed][locale];
  }
  if (trimmed.endsWith('·下水道')) {
    const base = trimmed.slice(0, -4);
    const locBase = DISTRICT_GLOSSARY[base]?.[locale] ?? base;
    return locale === 'en-US' ? `${locBase} · Sewers` : `${locBase}·下水道`;
  }
  return trimmed;
}

export function localizeCategory(catId: string, fallbackName: string, locale: ResolvedLocale): string {
  return CATEGORY_GLOSSARY[catId]?.[locale] ?? fallbackName;
}

export function localizeItem(itemId: string, fallbackName: string, locale: ResolvedLocale): string {
  return ITEM_GLOSSARY[itemId]?.[locale] ?? fallbackName;
}

export function localizeSewerScene(sceneId: string, fallbackName: string, locale: ResolvedLocale): string {
  if (SEWER_SCENE_GLOSSARY[sceneId]) {
    return SEWER_SCENE_GLOSSARY[sceneId][locale];
  }
  return localizeDistrict(fallbackName, locale);
}

export function localizeSewerShortName(sceneId: string, fallbackName: string, locale: ResolvedLocale): string {
  const full = localizeSewerScene(sceneId, fallbackName, locale);
  return full.replace(/\s*·\s*(下水道|Sewers)$/i, '');
}

export function localizeFloor(floorLabel: string, locale: ResolvedLocale): string {
  const trimmed = floorLabel.trim();
  return FLOOR_LABEL_GLOSSARY[trimmed]?.[locale] ?? trimmed;
}

export function localizeDeferredReason(reason: string, locale: ResolvedLocale): string {
  const trimmed = reason.trim();
  if (!trimmed) return '';
  return DEFERRED_REASON_GLOSSARY[trimmed]?.[locale] ?? trimmed;
}

export function localizeObjectiveText(objective: string | null | undefined, locale: ResolvedLocale): string {
  const key = (objective ?? '').trim();
  if (!key) return '';
  if (OBJECTIVE_GLOSSARY[key]) {
    return OBJECTIVE_GLOSSARY[key][locale];
  }
  if (locale === 'en-US') return `Objective: ${key}`;
  if (locale === 'zh-TW') return `挑戰目標：${key}`;
  return `挑战目标：${key}`;
}

export function localizeSector(sectorIdx: number | null | undefined, fallback: string, locale: ResolvedLocale): string {
  if (typeof sectorIdx === 'number' && sectorIdx >= 0 && sectorIdx < DIRECTION_SECTOR_GLOSSARY.length) {
    return DIRECTION_SECTOR_GLOSSARY[sectorIdx][locale];
  }
  return fallback;
}

export function localizeDistanceTier(tierKey: string | undefined, fallback: string, locale: ResolvedLocale): string {
  if (tierKey && DISTANCE_TIER_GLOSSARY[tierKey]) {
    return DISTANCE_TIER_GLOSSARY[tierKey][locale];
  }
  return fallback;
}

export function localizeDistanceMeters(
  meters: number | null | undefined,
  fallbackText: string,
  locale: ResolvedLocale,
): string {
  if (typeof meters === 'number' && Number.isFinite(meters)) {
    if (meters <= 8) {
      return DISTANCE_TIER_GLOSSARY.right_here[locale];
    }
    return locale === 'en-US' ? `~${Math.round(meters)}m` : locale === 'zh-TW' ? `約 ${Math.round(meters)}m` : `约 ${Math.round(meters)}m`;
  }
  if (fallbackText === '室内' || fallbackText === '室內') {
    return ELEVATION_SHORT_GLOSSARY.indoor[locale];
  }
  if (fallbackText === '查看大地图') {
    return locale === 'en-US' ? 'Open Map' : locale === 'zh-TW' ? '查看大地圖' : '查看大地图';
  }
  return fallbackText;
}

export function localizeHudRegionLabel(rawLabel: string, locale: ResolvedLocale): string {
  const trimmed = rawLabel.trim();
  if (!trimmed || locale === 'zh-CN') return trimmed;
  const parts = trimmed.split(/\s*·\s*/);
  if (parts.length === 2) {
    const left = localizeDistrict(parts[0], locale);
    const right =
      parts[1] === '室内'
        ? ELEVATION_SHORT_GLOSSARY.indoor[locale]
        : localizeFloor(parts[1], locale);
    return `${left} · ${right}`;
  }
  return localizeDistrict(trimmed, locale);
}

/** Formats a marker display name cleanly for the active locale without losing upstream custom titles. */
export function localizeMarkerName(
  rawName: string,
  itemId: string,
  region: string,
  locale: ResolvedLocale,
  title?: string | null,
): string {
  if (locale === 'zh-CN') {
    return rawName;
  }
  const itemLoc = ITEM_GLOSSARY[itemId]?.[locale];
  const regLoc = region ? localizeDistrict(region, locale) : '';
  if (itemLoc) {
    const cleanTitle = (title ?? '').trim();
    if (cleanTitle && !itemLoc.includes(cleanTitle)) {
      return regLoc ? `${itemLoc} · ${cleanTitle} (${regLoc})` : `${itemLoc} · ${cleanTitle}`;
    }
    return regLoc ? `${itemLoc} - ${regLoc}` : itemLoc;
  }
  return rawName;
}

/** Compact HUD/Radar marker name (strips redundant district suffix, preserves upstream title). */
export function localizeCompactMarkerName(
  rawName: string,
  itemId: string,
  locale: ResolvedLocale,
): string {
  if (locale === 'zh-CN') return rawName;
  const itemLoc = ITEM_GLOSSARY[itemId]?.[locale];
  if (!itemLoc) return rawName;
  const dotIdx = rawName.indexOf(' · ');
  if (dotIdx > 0) {
    const suffix = rawName.slice(dotIdx + 3).trim();
    if (suffix && !itemLoc.includes(suffix)) {
      return `${itemLoc} · ${suffix}`;
    }
  }
  return itemLoc;
}

/** Collects tri-lingual aliases for search indexing so users can search in CN/TW/EN seamlessly. */
export function getMarkerSearchAliases(marker: MarkerRecord): string {
  const parts: string[] = [];
  const cat = CATEGORY_GLOSSARY[marker.categoryId];
  if (cat) parts.push(cat['zh-TW'], cat['en-US']);
  const item = ITEM_GLOSSARY[marker.itemId];
  if (item) parts.push(item['zh-TW'], item['en-US']);
  if (marker.itemId === 'chest_gold') parts.push('gold chest');
  if (marker.itemId === 'chest_sky') parts.push('sky chest', 'balloon');
  const reg = DISTRICT_GLOSSARY[marker.resolvedRegion];
  if (reg) parts.push(reg['zh-TW'], reg['en-US']);
  if (marker.indoor) {
    const sc = SEWER_SCENE_GLOSSARY[marker.indoor.s];
    if (sc) parts.push(sc['zh-TW'], sc['en-US']);
  }
  if (marker.objective) {
    const obj = OBJECTIVE_GLOSSARY[marker.objective];
    if (obj) parts.push(obj['zh-TW'], obj['en-US']);
  }
  if (marker.passwords.length > 0) {
    parts.push('密码', '密碼', 'password', 'passcode', 'code', 'safe');
  }
  return parts.join(' ');
}
