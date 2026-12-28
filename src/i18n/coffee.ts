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

  const rvCutscene = /^过场自动点击继续（(.+)）$/.exec(raw);
  if (rvCutscene) return t('minigame.coffee.rvCutsceneClick', { kind: label(rvCutscene[1]) });

  const rvCutsceneDet = /^检测到(.+)，准备自动继续$/.exec(raw);
  if (rvCutsceneDet) return t('minigame.coffee.rvCutsceneDetected', { kind: label(rvCutsceneDet[1]) });

  const rvDragContact = /^拖动知情者排序（#(\d+) → #(\d+)）$/.exec(raw);
  if (rvDragContact) return t('minigame.coffee.rvDragContact', { from: rvDragContact[1], to: rvDragContact[2] });

  const rvDragCard = /^拖动调整手牌顺序（#(\d+) → #(\d+)）$/.exec(raw);
  if (rvDragCard) return t('minigame.coffee.rvDragCard', { from: rvDragCard[1], to: rvDragCard[2] });

  const rvSlot = /^(自动查看知情者|刷新知情者|自动查看火漆印章) #(\d+)(?: 详情)?$/.exec(raw);
  if (rvSlot) {
    if (rvSlot[1] === '自动查看知情者') return t('minigame.coffee.rvInspectContact', { slot: rvSlot[2] });
    if (rvSlot[1] === '刷新知情者') return t('minigame.coffee.rvRefreshContact', { slot: rvSlot[2] });
    return t('minigame.coffee.rvInspectSeal', { slot: rvSlot[2] });
  }

  const rvAction =
    /^(正在出牌|正在弃牌|正在购买|点击使用印章|展开火漆印章|确认使用印章|出售火漆印章|展开印章准备出售|出售知情者|展开知情者准备出售|选择出牌|选择弃牌|选择用印目标|取消选中|选牌核对等级)：(.*)$/.exec(
      raw,
    );
  if (rvAction) {
    const val = rvAction[2];
    switch (rvAction[1]) {
      case '正在出牌': return t('minigame.coffee.rvPlayCards', { cards: val });
      case '正在弃牌': return t('minigame.coffee.rvDiscardCards', { cards: val });
      case '正在购买': return t('minigame.coffee.rvBuyItem', { item: val });
      case '点击使用印章': return t('minigame.coffee.rvUseSeal', { item: val });
      case '展开火漆印章': return t('minigame.coffee.rvOpenSeal', { item: val });
      case '确认使用印章': return t('minigame.coffee.rvConfirmSealItem', { item: val });
      case '出售火漆印章': return t('minigame.coffee.rvSellSeal', { item: val });
      case '展开印章准备出售': return t('minigame.coffee.rvOpenSellSeal', { item: val });
      case '出售知情者': return t('minigame.coffee.rvSellContact', { item: val });
      case '展开知情者准备出售': return t('minigame.coffee.rvOpenSellContact', { item: val });
      case '选择出牌': return t('minigame.coffee.rvSelectPlay', { card: val });
      case '选择弃牌': return t('minigame.coffee.rvSelectDiscard', { card: val });
      case '选择用印目标': return t('minigame.coffee.rvSelectTarget', { card: val });
      case '取消选中': return t('minigame.coffee.rvDeselectCard', { card: val });
      case '选牌核对等级': return t('minigame.coffee.rvCheckLevelCard', { card: val });
    }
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
