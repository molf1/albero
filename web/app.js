// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

// Disable selecting and copying page content.
for (const type of ['copy', 'cut', 'contextmenu', 'dragstart', 'selectstart']) {
  document.addEventListener(type, (event) => event.preventDefault());
}

const cmdButtons = Array.from(document.querySelectorAll('.cmd'));

cmdButtons.forEach((btn) => {
  btn.addEventListener('click', async () => {
    const text = btn.dataset.copy;
    if (!text) return;

    const os = btn.querySelector('.os');
    if (!os) return;
    const original = os.textContent;

    try {
      await navigator.clipboard.writeText(text);
      os.textContent = 'copied';
      btn.classList.add('copied');
    } catch {
      os.textContent = 'select';
    }

    window.setTimeout(() => {
      os.textContent = original;
      btn.classList.remove('copied');
    }, 1400);
  });
});
