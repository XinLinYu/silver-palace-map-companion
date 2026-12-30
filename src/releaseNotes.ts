import type { ResolvedLocale } from './i18n/types';

export interface ReleaseHighlightItem {
  title: string;
  desc: string;
}

export interface VersionReleaseNotes {
  version: string;
  items: Record<ResolvedLocale, readonly ReleaseHighlightItem[]>;
}

const RELEASE_NOTES: Record<string, VersionReleaseNotes> = {
  '1.5.2': {
    version: '1.5.2',
    items: {
      'zh-CN': [
        {
          title: '小游戏助手 · 咖啡工坊',
          desc: '支持纯视觉提示与自动执行，涵盖订单识别、温控与奶泡求解，提供切窗与 Alt+F10 急停保护。',
        },
        {
          title: '小游戏助手 · 红藤秘弈',
          desc: '支持离线识牌算分、用印与商店决策及全自动闭环，配备实时双 HUD 与本地学习库。',
        },
        {
          title: '识别修复与全端优化',
          desc: '修复红藤分数重读、用印选牌与知情者识别问题，新增远程串流自动 WGC，优化路线与手机同步。',
        },
      ],
      'zh-TW': [
        {
          title: '小遊戲助手 · 咖啡工坊',
          desc: '支援純視覺提示與自動執行，涵蓋訂單辨識、溫控與奶泡求解，提供切窗與 Alt+F10 急停保護。',
        },
        {
          title: '小遊戲助手 · 紅藤秘弈',
          desc: '支援離線識牌算分、用印與商店決策及全自動閉環，配備即時雙 HUD 與本機學習庫。',
        },
        {
          title: '辨識修復與全端最佳化',
          desc: '修復紅藤分數重讀、用印選牌與知情者辨識問題，新增遠端串流自動 WGC，最佳化路線與手機同步。',
        },
      ],
      'en-US': [
        {
          title: 'Minigame Assist: Coffee Workshop',
          desc: 'Visual hints and opt-in auto-execute for orders, heating, and frothing, with focus-loss and Alt+F10 safety stops.',
        },
        {
          title: 'Minigame Assist: RedVine Copilot',
          desc: 'Offline OCR table scoring, wax seal & shop guidance, live dual HUD, and full auto-execute support.',
        },
        {
          title: 'Fixes, Capture & Sync',
          desc: 'Hardened RedVine score/seal/contact OCR, added remote-display auto-WGC, and sped up routing & phone sync.',
        },
      ],
    },
  },
  '1.4.0': {
    version: '1.4.0',
    items: {
      'zh-CN': [
        {
          title: '路线规划与全端同步',
          desc: '支持最短清图、最高价值与收益优先路线；大地图、HUD、悬浮小地图与手机端全程同步，收集任一点位自动更新路径。',
        },
        {
          title: '手机地图完整操控',
          desc: '局域网扫码连手机即可追踪、标收集、稍后再拿、写备忘、校准高度与规划路线，与电脑端实时双向同步。',
        },
        {
          title: '反应釜晶体统计',
          desc: '左侧一键查看全图与筛选后的剩余晶体预估，支持按类型与城区查看明细。',
        },
      ],
      'zh-TW': [
        {
          title: '路線規劃與全端同步',
          desc: '支援最短清圖、最高價值與收益優先路線；大地圖、HUD、懸浮小地圖與手機端全程同步，收集任一點位自動更新路徑。',
        },
        {
          title: '手機地圖完整操控',
          desc: '區域網路掃碼連手機即可追蹤、標收集、稍後再拿、寫備忘、校準高度與規劃路線，與電腦端即時雙向同步。',
        },
        {
          title: '反應釜晶體統計',
          desc: '左側一鍵查看全圖與篩選後的剩餘晶體預估，支援依類型與城區查看明細。',
        },
      ],
      'en-US': [
        {
          title: 'Route Planning Across Every View',
          desc: 'Plan shortest, highest-value, or efficiency routes synced live across the main map, HUD, floating minimap, and phone.',
        },
        {
          title: 'Full Two-Way Phone Companion',
          desc: 'Scan via LAN to collect, track, defer, add notes, calibrate elevation, and plan routes on your phone in real time.',
        },
        {
          title: 'Reactor Crystal Stats',
          desc: 'Check estimated remaining crystals globally or under your active filters, broken down by type or district.',
        },
      ],
    },
  },
};

export function normalizeVersionKey(version: string): string {
  return version.trim().replace(/^[vV]/, '');
}

export function getInAppReleaseHighlights(
  version: string,
  locale: ResolvedLocale,
): readonly ReleaseHighlightItem[] {
  const key = normalizeVersionKey(version);
  const entry = RELEASE_NOTES[key];
  if (entry) {
    return entry.items[locale] ?? entry.items['zh-CN'];
  }
  if (locale === 'en-US') {
    return [
      {
        title: 'Improvements & Stability',
        desc: 'Includes feature refinements, layout fixes, and performance optimizations.',
      },
    ];
  }
  if (locale === 'zh-TW') {
    return [
      {
        title: '功能最佳化與體驗修復',
        desc: '包含功能改進、介面細節與效能最佳化。',
      },
    ];
  }
  return [
    {
      title: '功能优化与体验修复',
      desc: '包含新功能改进、界面细节调整与性能优化。',
    },
  ];
}
