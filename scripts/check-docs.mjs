#!/usr/bin/env node
// 文档闸：断链 / 写死绝对路径 / 版本头漂移 / 索引对账
// 归档区（docs/archive/）按项目收纳纪律只作历史查证，不纳入检查。
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const docsDir = path.join(root, 'docs');
const pkg = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));
const docs = fs.readdirSync(docsDir).filter((f) => f.endsWith('.md'));
const readme = fs.readFileSync(path.join(docsDir, 'README.md'), 'utf8');

const errors = [];
const linkRe = /\[[^\]]*\]\(([^)\s]+)\)/g;

// 版本头正则（放宽版）+ 自检：闸自己写错也得能被发现，否则"绿"毫无意义
const VERSION_HEAD = /版本[^\n]{0,12}?v?(\d+\.\d+\.\d+)/;
const VERSION_SELFTEST = [
  ['版本头对齐 v9.9.9', true],
  ['> 版本：v9.9.9（随主线）', true],
  ['> 版本：v0.4.0（基线版本，非现状）', true],
  ['> 项目：Sensend v0.4.0', false],
  ['Notion API 版本：2022-06-28', false],
];
for (const [line, shouldHit] of VERSION_SELFTEST) {
  if (VERSION_HEAD.test(line) !== shouldHit) {
    console.error(`check-docs 自检失败：版本头正则对「${line}」判定错误（应为 ${shouldHit}）`);
    process.exit(1);
  }
}

for (const file of docs) {
  const full = path.join(docsDir, file);
  const text = fs.readFileSync(full, 'utf8');
  const lines = text.split(/\r?\n/);

  // 1) 版本头：头部 15 行内出现「版本 … vX.Y.Z」且与 package.json 不一致时，该行必须标「基线」
  //    2026-12-15：原来只认「版本：」，于是文档索引里的「…（版本头对齐 v0.5.6）」整条漏检
  //    （实际已漂两个版本）。放宽到「版本 + 12 字以内 + vX.Y.Z」，覆盖「版本头对齐 / 版本基线」等变体；
  //    仍要求带「基线」才豁免，不给历史文档逼着改假版本号。
  const vline = lines.slice(0, 15).find((l) => VERSION_HEAD.test(l));
  const vm0 = vline && vline.match(VERSION_HEAD);
  if (vm0 && vm0[1] !== pkg.version && !/基线/.test(vline)) {
    errors.push(`${file} 头部版本 v${vm0[1]} ≠ package.json v${pkg.version}，且未标注「基线」`);
  }

  // 2) 索引对账：README 之外每篇都必须在 README 里出现
  if (file !== 'README.md' && !readme.includes('`' + file + '`')) {
    errors.push(`docs/README.md 索引缺少 ${file}`);
  }

  // 3) 链接：写死绝对路径一律报错；相对路径必须落地存在
  let m;
  while ((m = linkRe.exec(text))) {
    const target = m[1];
    if (/^(https?:|mailto:|#)/.test(target)) continue;
    const line = text.slice(0, m.index).split('\n').length;
    if (target.startsWith('file:///') || /^[a-zA-Z]:[\\/]/.test(target)) {
      errors.push(`${file}:${line} 写死绝对路径 ${target}`);
      continue;
    }
    const clean = target.split('#')[0];
    if (!clean) continue;
    if (!fs.existsSync(path.resolve(docsDir, decodeURIComponent(clean)))) {
      errors.push(`${file}:${line} 死链 ${target}`);
    }
  }
}

if (errors.length) {
  console.error(`文档闸未通过（${errors.length} 项）：`);
  for (const e of errors) console.error('  - ' + e);
  process.exit(1);
}
console.log(`文档闸通过：${docs.length} 篇现行文档，无断链 / 绝对路径 / 版本漂移 / 索引缺口。`);
