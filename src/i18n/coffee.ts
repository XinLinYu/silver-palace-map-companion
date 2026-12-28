import { getResolvedLocale, t, type MessageKey } from './index';
import { zhCN } from './locales/zh-CN';

// The native diagnostic, sidebar and overlay payloads carry the same readable
// Chinese labels. Keep those payloads intact when switching locales mid-order.
const labels = new Map<string, MessageKey>();
for (const key of Object.keys(zhCN) as MessageKey[]) {
  if (key.startsWith('minigame.coffee.')) labels.set(zhCN[key], key);
}

function label(raw: string): string {
  const key = labels.get(raw);
  return key ? t(key) : raw;
}

export function coffeeText(raw: string): string {
  if (getResolvedLocale() === 'zh-CN' || !raw) return raw;
  const key = labels.get(raw);
  if (key) return t(key);

  const completed = /^(.+)（本次完成 (\d+) 杯）$/.exec(raw);
  if (completed) {
    return coffeeText(completed[1]) + t('minigame.coffee.completedSuffix', { count: completed[2] });
  }

  const release = /^松开 (.+) 后开始自动执行$/.exec(raw);
  if (release) return t('minigame.coffee.release', { key: release[1] });

  const autoStarted = /^自动执行已启动（(.+) \/ (.+) \/ 移动鼠标即可急停）$/.exec(raw);
  if (autoStarted) {
    return t('minigame.coffee.autoStarted', { toggle: autoStarted[1], stop: autoStarted[2] });
  }

  const visualStarted = /^纯视觉提示已启动（按 (.+) 停止）$/.exec(raw);
  if (visualStarted) {
    return t('minigame.coffee.visualStarted', { toggle: visualStarted[1] });
  }

  const item = /^(✓ |\d+ · )?([^ (]+)( \(\d+%\))?$/.exec(raw);
  if (item && labels.has(item[2])) return (item[1] ?? '') + label(item[2]) + (item[3] ?? '');

  const selection =
    /^(本页应选：|正在选择：|正在取消多余配料：|下一单预告：|本页无需添加（)(.+?)(?: → 按空格下一步|），可以直接下一步)?$/.exec(
      raw,
    );
  if (!selection) return raw;
  const items = selection[2].split(' + ').map(label).join(' + ');
  if (selection[1] === '正在选择：') return t('minigame.coffee.autoSelect', { items });
  if (selection[1] === '正在取消多余配料：') return t('minigame.coffee.autoDeselect', { items });
  if (selection[1] === '下一单预告：') return t('minigame.coffee.hintPreview', { items });
  if (selection[1] === '本页无需添加（') return t('minigame.coffee.emptyPage', { items });
  return t('minigame.coffee.hintSelect', { items });
}
