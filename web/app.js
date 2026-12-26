// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

import { LivingBonsai } from './bonsai.js';

const canvas = document.getElementById('bonsai-canvas');
const titleEl = document.getElementById('title-text');
const subtitleEl = document.getElementById('subtitle-text');
const actions = document.getElementById('actions');
const installPanel = document.getElementById('install-panel');
const btnInstall = document.getElementById('btn-install');
const btnBack = document.getElementById('btn-back');
const copyBtns = Array.from(document.querySelectorAll('.copy'));

new LivingBonsai(canvas).start();

const reducedMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches || false;

function typeTerminal(el, finalText, stepMs, startDelay) {
  if (reducedMotion || !el) {
    if (el) el.textContent = finalText;
    return;
  }

  const glyphs = '.:+*~/_-';
  let index = 0;
  el.textContent = '';

  window.setTimeout(() => {
    const timer = window.setInterval(() => {
      index += 1;
      if (index >= finalText.length) {
        el.textContent = finalText;
        window.clearInterval(timer);
        return;
      }
      const next = finalText[index] === ' ' ? ' ' : glyphs[(index * 7) % glyphs.length];
      el.textContent = finalText.slice(0, index) + next;
    }, stepMs);
  }, startDelay);
}

typeTerminal(titleEl, 'Albero', 42, 40);
typeTerminal(subtitleEl, 'Git history, grown as a living bonsai.', 14, 210);

function showInstall() {
  actions.hidden = true;
  installPanel.hidden = false;
}

function showActions() {
  installPanel.hidden = true;
  actions.hidden = false;
}

btnInstall.addEventListener('click', showInstall);
btnBack.addEventListener('click', showActions);

window.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && !installPanel.hidden) {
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
      btn.classList.add('copied');
      window.setTimeout(() => {
        btn.textContent = '[copy]';
        btn.classList.remove('copied');
      }, 1300);
    } catch {
      btn.textContent = '[select]';
    }
  });
});
