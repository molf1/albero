// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

import { LivingBonsai } from './bonsai.js';

const canvas = document.getElementById('bonsai-canvas');
const titleEl = document.getElementById('title-text');
const subtitleEl = document.getElementById('subtitle-text');
const ctaRow = document.getElementById('cta-row');
const installPanel = document.getElementById('install-panel');
const btnInstall = document.getElementById('btn-install');
const btnBack = document.getElementById('btn-back');
const copyBtns = Array.from(document.querySelectorAll('.tui-copy'));

const bonsai = new LivingBonsai(canvas);
bonsai.start();

const reducedMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches || false;

function runTerminalType(el, finalText, stepMs, startDelay) {
  if (reducedMotion || !el) {
    if (el) el.textContent = finalText;
    return;
  }

  const glyphs = '.:+*~/_-';
  let idx = 0;
  el.textContent = '';

  window.setTimeout(() => {
    const timer = window.setInterval(() => {
      idx += 1;
      if (idx >= finalText.length) {
        el.textContent = finalText;
        window.clearInterval(timer);
        return;
      }
      const nextChar = finalText[idx] === ' ' ? ' ' : glyphs[(idx * 7) % glyphs.length];
      el.textContent = finalText.slice(0, idx) + nextChar;
    }, stepMs);
  }, startDelay);
}

runTerminalType(titleEl, 'Albero', 42, 40);
runTerminalType(subtitleEl, 'Git history, grown as a living bonsai.', 14, 210);

let isTransitioning = false;

function showInstall() {
  if (isTransitioning || !installPanel.hidden) return;
  isTransitioning = true;
  ctaRow.classList.add('is-leaving');

  window.setTimeout(() => {
    ctaRow.hidden = true;
    ctaRow.classList.remove('is-leaving');
    installPanel.hidden = false;
    isTransitioning = false;
  }, 150);
}

function showActions() {
  if (isTransitioning || installPanel.hidden) return;
  isTransitioning = true;
  installPanel.classList.add('is-leaving');

  window.setTimeout(() => {
    installPanel.hidden = true;
    installPanel.classList.remove('is-leaving');
    ctaRow.hidden = false;
    isTransitioning = false;
  }, 130);
}

btnInstall.addEventListener('click', showInstall);
btnBack.addEventListener('click', showActions);

window.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !installPanel.hidden) {
    showActions();
  }
});

copyBtns.forEach((btn) => {
  btn.addEventListener('click', async () => {
    const text = btn.dataset.copy;
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      btn.textContent = '[copied]';
      btn.classList.add('is-copied');
      window.setTimeout(() => {
        btn.textContent = '[copy]';
        btn.classList.remove('is-copied');
      }, 1300);
    } catch {
      btn.textContent = '[select]';
    }
  });
});
