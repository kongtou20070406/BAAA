import test from 'node:test';
import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import ts from 'typescript';

const shared = new URL('../src/shared/', import.meta.url);
const read = (path) => readFile(new URL(path, shared), 'utf8');
const compiled = ts.transpileModule(await read('skins.ts'), { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
const { skins, normalizeSkin, defaultSkin } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);

/** 去掉注释后拆成规则块。皮肤与主题文件里只有一层规则，不需要完整的 CSS 解析器。 */
function blocks(css) {
  const clean = css.replace(/\/\*[\s\S]*?\*\//g, '');
  return [...clean.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({
    selector: m[1].trim().replace(/\s+/g, ' '),
    declarations: m[2].split(';').map((d) => d.trim()).filter(Boolean).map((d) => {
      const i = d.indexOf(':');
      return [d.slice(0, i).trim(), d.slice(i + 1).trim()];
    }),
  }));
}

const themeTokens = new Map(
  blocks(await read('theme.css'))
    .filter((b) => b.selector.split(',').some((s) => s.trim() === ':root'))
    .flatMap((b) => b.declarations.filter(([name]) => name.startsWith('--bax-'))),
);
const skinFiles = (await readdir(new URL('skins/', shared))).filter((f) => f.endsWith('.css') && f !== 'index.css');
const skinTokens = new Map(
  await Promise.all(skinFiles.map(async (file) => [file.replace(/\.css$/, ''), blocks(await read(`skins/${file}`))])),
);

test('every built-in skin except the base theme has exactly one CSS file, imported by index.css', async () => {
  const ids = skins.map((s) => s.id).filter((id) => id !== 'default');
  assert.deepEqual([...skinTokens.keys()].sort(), [...ids].sort());
  const index = await read('skins/index.css');
  for (const id of ids) assert.match(index, new RegExp(`@import "\\./${id}\\.css";`));
  assert.equal(new Set(skins.map((s) => s.id)).size, skins.length);
});

test('skin files only override variables that theme.css declares, inside their own [data-skin] block', () => {
  for (const [id, list] of skinTokens) {
    assert.ok(list.length > 0, id);
    for (const block of list) {
      assert.equal(block.selector, `[data-skin="${id}"]`);
      for (const [name] of block.declarations) {
        assert.ok(name.startsWith('--bax-'), `${id}: ${name} 不是皮肤变量`);
        assert.ok(themeTokens.has(name), `${id}: ${name} 在 theme.css 里没有默认值`);
      }
    }
  }
});

test('unknown or missing skin ids fall back to the default skin', () => {
  assert.equal(defaultSkin, 'broken-arrow');
  assert.deepEqual(skins.map(s => [s.id, s.name]), [['broken-arrow', '断箭'], ['default', '经典'], ['thermal', '热成像'], ['orbital', '轨道']]);
  for (const s of skins) assert.equal(normalizeSkin(s.id), s.id);
  for (const value of [undefined, null, '', 'missing', 3, { id: 'broken-arrow' }]) assert.equal(normalizeSkin(value), defaultSkin);
});

// ---------------------------------------------------------------- 对比度（WCAG AA，正文 4.5:1）

function tokensOf(id) {
  const own = skinTokens.get(id)?.flatMap((b) => b.declarations) ?? [];
  return new Map([...themeTokens, ...own]);
}

function resolve(tokens, name) {
  const value = tokens.get(name);
  const ref = /^var\((--bax-[\w-]+)\)$/.exec(value ?? '');
  return ref ? resolve(tokens, ref[1]) : value;
}

function parseColor(value) {
  let m = /^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.exec(value);
  if (m) {
    const hex = m[1].length === 3 ? [...m[1]].map((c) => c + c).join('') : m[1];
    const [r, g, b, a = 255] = hex.match(/../g).map((h) => parseInt(h, 16));
    return [r, g, b, a / 255];
  }
  m = /^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)(?:\s*[,/]\s*([\d.]+))?\s*\)$/.exec(value);
  if (m) return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] == null ? 1 : Number(m[4])];
  m = /^([\d.]+)\s+([\d.]+)\s+([\d.]+)$/.exec(value);
  if (m) return [Number(m[1]), Number(m[2]), Number(m[3]), 1];
  throw new Error(`无法解析颜色：${value}`);
}

const over = (top, bottom) => [0, 1, 2].map((i) => top[i] * top[3] + bottom[i] * (1 - top[3])).concat(1);

function luminance([r, g, b]) {
  const channel = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

function contrast(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

// 作为文字出现的颜色。--bax-faint 只用于次要标注和禁用状态，不在此列；强调色本身只作填充，文字用 --bax-accent-text。
const textTokens = [
  '--bax-fg', '--bax-soft', '--bax-muted', '--bax-accent-text', '--bax-value', '--bax-good', '--bax-warn', '--bax-bad', '--bax-friend', '--bax-foe', '--bax-alpha', '--bax-bravo',
  // 链接、玩家标签、平局、样本提示与实力评级五档
  '--bax-link', '--bax-badge', '--bax-unit-preference', '--bax-danger', '--bax-info', '--bax-draw', '--bax-caution', '--bax-tier-1', '--bax-tier-2', '--bax-tier-3', '--bax-tier-4', '--bax-tier-5',
];

test('text colours of every skin reach 4.5:1 on the background and both surfaces', () => {
  for (const { id } of skins) {
    const tokens = tokensOf(id);
    const color = (name) => parseColor(resolve(tokens, name));
    const bg = color('--bax-bg-rgb');
    const surface = over(color('--bax-surface'), bg);
    const surface2 = over(color('--bax-surface-2'), surface);
    for (const name of textTokens) {
      for (const [label, ground] of [['bg', bg], ['surface', surface], ['surface-2', surface2]]) {
        const ratio = contrast(over(color(name), ground), ground);
        assert.ok(ratio >= 4.5, `${id}: ${name} 在 ${label} 上只有 ${ratio.toFixed(2)}:1`);
      }
    }
    const accent = color('--bax-accent');
    const onAccent = contrast(color('--bax-on-accent'), accent);
    assert.ok(onAccent >= 4.5, `${id}: 主按钮文字只有 ${onAccent.toFixed(2)}:1`);
  }
});

/** 多层背景（图片、渐变加底色）取最后一层的底色。 */
function groundOf(tokens, name) {
  const value = resolve(tokens, name);
  const layers = value.split(/,(?![^(]*\))/).map((s) => s.trim());
  const last = layers.at(-1);
  const ref = /^var\((--bax-[\w-]+)\)$/.exec(last);
  return ref ? resolve(tokens, ref[1]) : last;
}

test('navigation and overlay header text colours reach 4.5:1 on their own grounds', () => {
  for (const { id } of skins) {
    const tokens = tokensOf(id);
    const color = (name) => parseColor(resolve(tokens, name));
    const bg = color('--bax-bg-rgb');
    const nav = over(parseColor(groundOf(tokens, '--bax-nav-bg')), bg);
    const navControl = over(color('--bax-nav-surface'), nav);
    for (const name of ['--bax-nav-fg', '--bax-nav-muted', '--bax-nav-bad', '--bax-brand']) {
      for (const [label, ground] of [['nav', nav], ['nav-surface', navControl]]) {
        if (name === '--bax-brand' && label !== 'nav') continue;
        const ratio = contrast(over(color(name), ground), ground);
        assert.ok(ratio >= 4.5, `${id}: ${name} 在 ${label} 上只有 ${ratio.toFixed(2)}:1`);
      }
    }
    const headValue = resolve(tokens, '--bax-overlay-head-bg');
    const head = headValue === 'transparent' ? bg : over(parseColor(headValue), bg);
    const chip = over(color('--bax-overlay-head-surface'), head);
    for (const name of ['--bax-overlay-head-fg', '--bax-overlay-head-muted', '--bax-overlay-head-value']) {
      const ratio = contrast(over(color(name), head), head);
      assert.ok(ratio >= 4.5, `${id}: ${name} 在悬浮窗标题行上只有 ${ratio.toFixed(2)}:1`);
    }
    // 阶段标签：对局中、部署阶段的文字在标签底色上
    for (const name of ['--bax-overlay-head-good', '--bax-overlay-head-warn', '--bax-overlay-head-muted']) {
      const ratio = contrast(over(color(name), chip), chip);
      assert.ok(ratio >= 4.5, `${id}: ${name} 在悬浮窗阶段标签上只有 ${ratio.toFixed(2)}:1`);
    }
  }
});

// ---------------------------------------------------------------- 对局回放（src/main/replay-skin.css）

test('replay HUD text colours reach 4.5:1 on the HUD panel and its controls', () => {
  for (const { id } of skins) {
    const tokens = tokensOf(id);
    const color = (name) => parseColor(resolve(tokens, name));
    // 读数叠在深色的回放地图上；底板按不透明计算，比实际的 82%～96% 更保守
    const panel = color('--bax-replay-hud-bg');
    const control = over(color('--bax-replay-hud-surface'), panel);
    // 队伍色在画面上也写成文字：目标区名、击毁报幕与摧毁列表里的单位名
    for (const name of ['--bax-replay-hud-fg', '--bax-replay-hud-soft', '--bax-replay-hud-warn',
      '--bax-replay-friend', '--bax-replay-foe', '--bax-replay-alpha', '--bax-replay-bravo']) {
      for (const [label, ground] of [['hud-bg', panel], ['hud-surface', control]]) {
        const ratio = contrast(over(color(name), ground), ground);
        assert.ok(ratio >= 4.5, `${id}: ${name} 在 ${label} 上只有 ${ratio.toFixed(2)}:1`);
      }
    }
  }
});

test('every skin names a replay theme that src/replay/theme.ts defines', async () => {
  const source = await readFile(new URL('../replay/theme.ts', shared), 'utf8');
  const ids = [...source.matchAll(/^\s+id: "([\w-]+)",$/gm)].map((m) => m[1]);
  assert.ok(ids.includes('briefing'), ids.join());
  for (const { id } of skins) {
    const value = resolve(tokensOf(id), '--bax-replay-theme');
    assert.ok(ids.includes(value), `${id}: --bax-replay-theme 是 ${value}，回放主题只有 ${ids.join('、')}`);
  }
});

test('the replay bridge sets every viewer variable from skin variables', async () => {
  const viewer = await readFile(new URL('../replay/viewer.css', shared), 'utf8');
  const root = /^\.rv \{([^}]*)\}/m.exec(viewer.replace(/\/\*[\s\S]*?\*\//g, ''));
  assert.ok(root, 'viewer.css 里找不到 .rv 规则');
  const declared = [...root[1].matchAll(/(--rv-[\w-]+)\s*:/g)].map((m) => m[1]);
  assert.ok(declared.length > 20, declared.join());
  const bridge = blocks(await readFile(new URL('../main/replay-skin.css', shared), 'utf8'));
  assert.deepEqual(bridge.map((b) => b.selector), ['.bax-replay .rv']);
  const mapped = new Map(bridge[0].declarations);
  // --rv-bg 是地图底色，来自回放主题
  for (const name of declared.filter((n) => n !== '--rv-bg')) assert.ok(mapped.has(name), `replay-skin.css 没有接上 ${name}`);
  for (const [name, value] of mapped) {
    assert.ok(declared.includes(name), `${name} 不是 viewer.css 声明的变量`);
    for (const [, ref] of value.matchAll(/var\((--[\w-]+)\)/g)) {
      assert.ok(themeTokens.has(ref), `${name} 引用的 ${ref} 在 theme.css 里没有默认值`);
    }
  }
});
