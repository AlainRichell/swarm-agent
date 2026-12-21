(() => {
  'use strict';

  const TOUR = window.__SWARM_TOUR__;
  if (!TOUR || !Array.isArray(TOUR.steps) || TOUR.steps.length === 0) return;

  const TOTAL = TOUR.steps.length;
  const STORAGE_KEY = 'swarm:tour:' + TOUR.id + ':step';
  const SEARCH_TIMEOUT_MS = 8000;
  const EXPECT_LABEL = { click: 'Click', type: 'Fill', observe: 'Continue' };
  const initialIndex = loadIndex();
  if (initialIndex >= TOTAL) return;

  function loadIndex() {
    try {
      const raw = sessionStorage.getItem(STORAGE_KEY);
      if (raw === null) return 0;
      const value = parseInt(raw, 10);
      return Number.isFinite(value) && value >= 0 ? value : 0;
    } catch (error) {
      return 0;
    }
  }

  function saveIndex(value) {
    try {
      sessionStorage.setItem(STORAGE_KEY, String(value));
    } catch (error) {
      /* sessionStorage can be blocked in sandboxed frames; the tour still works without navigation memory. */
    }
  }

  function clearIndex() {
    try {
      sessionStorage.removeItem(STORAGE_KEY);
    } catch (error) {
      /* ignore */
    }
  }

  const host = document.createElement('div');
  host.id = 'swarm-tour-root';
  host.style.cssText = 'position:fixed;top:0;left:0;z-index:2147483647;pointer-events:none;';
  host.dataset.swarmState = 'idle';
  host.dataset.swarmStep = String(initialIndex);

  const shadow = host.attachShadow({ mode: 'open' });
  shadow.innerHTML = `
    <style>
      * { box-sizing: border-box; }
      .s-ring {
        position: fixed; display: none; z-index: 2147483646;
        border: 3px solid #fbbf24;
        box-shadow: 0 0 0 4px rgba(251, 191, 36, .22), 0 0 26px rgba(251, 191, 36, .42);
        pointer-events: none;
        transition: left .12s ease, top .12s ease, width .12s ease, height .12s ease, border-radius .12s ease;
      }
      .s-arrow {
        position: fixed; display: none; z-index: 2147483647;
        width: 44px; height: 44px; pointer-events: none;
        animation: s-bob 1.1s ease-in-out infinite;
        filter: drop-shadow(0 4px 8px rgba(2, 6, 23, .38));
      }
      .s-arrow svg { display: block; width: 100%; height: 100%; transition: transform .15s ease; }
      .s-arrow.is-up svg { transform: rotate(180deg); }
      .s-arrow.is-left svg { transform: rotate(90deg); }
      .s-arrow.is-right svg { transform: rotate(-90deg); }
      .s-tip {
        position: fixed; display: none; z-index: 2147483647;
        width: max-content; max-width: 340px;
        background: #0f172a; color: #f8fafc;
        border: 1px solid #334155; border-radius: 14px;
        padding: 12px 14px;
        box-shadow: 0 18px 40px rgba(2, 6, 23, .45), 0 2px 8px rgba(2, 6, 23, .3);
        pointer-events: auto;
        font-family: ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif;
        font-size: 14px; line-height: 1.45; text-align: left;
      }
      .s-kicker {
        margin-bottom: 6px;
        color: #fbbf24;
        font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
        font-size: 10px; font-weight: 700; letter-spacing: .12em; text-transform: uppercase;
      }
      .s-hint { color: #f1f5f9; overflow-wrap: anywhere; }
      .s-actions { display: flex; align-items: center; gap: 8px; margin-top: 10px; }
      .s-actions button {
        margin: 0; appearance: none; cursor: pointer;
        border-radius: 8px; border: 1px solid transparent;
        padding: 7px 12px;
        font-family: inherit; font-size: 12.5px; font-weight: 650; line-height: 1.2;
      }
      .s-next { margin-left: auto; background: #fbbf24; color: #111827; border-color: #fbbf24; }
      .s-next:hover { background: #fcd34d; }
      .s-exit { margin-left: auto; background: transparent; color: #94a3b8; border-color: #334155; }
      .s-exit:hover { color: #e2e8f0; border-color: #64748b; }
      .s-retry { display: none; background: transparent; color: #fbbf24; border-color: #a16207; }
      .s-retry:hover { background: rgba(251, 191, 36, .12); }
      .s-toast {
        position: fixed; left: 50%; bottom: 22px; transform: translateX(-50%);
        display: none; z-index: 2147483647;
        background: #0f172a; color: #f8fafc;
        border: 1px solid #334155; border-radius: 999px;
        padding: 9px 16px;
        box-shadow: 0 12px 30px rgba(2, 6, 23, .4);
        pointer-events: none;
        font-family: ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, Arial, sans-serif;
        font-size: 13px; font-weight: 600; white-space: nowrap;
      }
      .s-shake { animation: s-shake .28s ease; }
      @keyframes s-bob { 0%, 100% { transform: translateY(0); } 50% { transform: translateY(6px); } }
      @keyframes s-shake {
        0%, 100% { transform: translateX(0); }
        25% { transform: translateX(-5px); }
        75% { transform: translateX(5px); }
      }
      @media (prefers-reduced-motion: reduce) {
        .s-arrow, .s-shake { animation: none; }
        .s-ring, .s-arrow svg { transition: none; }
      }
    </style>
    <div class="s-ring" aria-hidden="true"></div>
    <div class="s-arrow" aria-hidden="true">
      <svg viewBox="0 0 44 44" fill="none" xmlns="http://www.w3.org/2000/svg">
        <path d="M22 5V37" stroke="#fbbf24" stroke-width="4.5" stroke-linecap="round"/>
        <path d="M10.5 26.5L22 38L33.5 26.5" stroke="#fbbf24" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round"/>
      </svg>
    </div>
    <div class="s-tip" data-swarm-panel role="dialog" aria-label="SWARM guided tour">
      <div class="s-kicker" data-swarm-kicker></div>
      <div class="s-hint" data-swarm-hint aria-live="polite"></div>
      <div class="s-actions">
        <button type="button" class="s-retry" data-swarm-retry>Try again</button>
        <button type="button" class="s-next" data-swarm-next>Next</button>
        <button type="button" class="s-exit" data-swarm-exit>Exit</button>
      </div>
    </div>
    <div class="s-toast" data-swarm-toast role="status" aria-live="polite"></div>
  `;
  (document.documentElement || document).appendChild(host);

  const ring = shadow.querySelector('.s-ring');
  const arrow = shadow.querySelector('.s-arrow');
  const tip = shadow.querySelector('.s-tip');
  const kicker = shadow.querySelector('[data-swarm-kicker]');
  const hint = shadow.querySelector('[data-swarm-hint]');
  const nextBtn = shadow.querySelector('[data-swarm-next]');
  const retryBtn = shadow.querySelector('[data-swarm-retry]');
  const exitBtn = shadow.querySelector('[data-swarm-exit]');
  const toast = shadow.querySelector('[data-swarm-toast]');

  let phase = 'idle';
  let stepIndex = initialIndex;
  let currentStep = null;
  let currentTarget = null;
  let clickHandler = null;
  let searchTimer = null;
  let searchGeneration = 0;
  let toastTimer = null;

  function setPhase(name) {
    phase = name;
    host.dataset.swarmState = name;
  }

  function setStep(value) {
    stepIndex = value;
    host.dataset.swarmStep = String(value);
  }

  function show(element, visible) {
    element.style.display = visible ? 'block' : 'none';
  }

  function hideAll() {
    show(ring, false);
    show(arrow, false);
    show(tip, false);
    hideToast();
  }

  function hideToast() {
    if (toastTimer) {
      clearTimeout(toastTimer);
      toastTimer = null;
    }
    show(toast, false);
  }

  function showToast(message, autoHideMs) {
    if (toastTimer) {
      clearTimeout(toastTimer);
      toastTimer = null;
    }
    toast.textContent = message;
    show(toast, true);
    if (autoHideMs) {
      toastTimer = setTimeout(() => {
        show(toast, false);
        toastTimer = null;
      }, autoHideMs);
    }
  }

  function isVisible(element) {
    const rect = element.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return false;
    const style = getComputedStyle(element);
    return style.display !== 'none' && style.visibility !== 'hidden';
  }

  function cleanupCurrent() {
    searchGeneration += 1;
    if (searchTimer) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
    if (clickHandler && currentTarget) {
      currentTarget.removeEventListener('click', clickHandler, true);
    }
    clickHandler = null;
    currentTarget = null;
    currentStep = null;
  }

  function place() {
    if (!currentTarget) return;
    const rect = currentTarget.getBoundingClientRect();
    const pad = 5;
    ring.style.left = rect.left - pad + 'px';
    ring.style.top = rect.top - pad + 'px';
    ring.style.width = Math.max(0, rect.width + pad * 2) + 'px';
    ring.style.height = Math.max(0, rect.height + pad * 2) + 'px';
    let radius = 8;
    try {
      radius = parseFloat(getComputedStyle(currentTarget).borderTopLeftRadius) || 8;
    } catch (error) {
      radius = 8;
    }
    ring.style.borderRadius = Math.min(radius + 6, 24) + 'px';

    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const margin = 12;
    const gap = 58;
    const arrowSize = 44;
    const tipWidth = tip.offsetWidth;
    const tipHeight = tip.offsetHeight;
    const spaceAbove = rect.top;
    const spaceBelow = vh - rect.bottom;
    const spaceLeft = rect.left;
    const spaceRight = vw - rect.right;

    const fits = {
      top: spaceAbove >= tipHeight + gap,
      bottom: spaceBelow >= tipHeight + gap,
      left: spaceLeft >= tipWidth + gap && tipHeight + margin * 2 <= vh,
      right: spaceRight >= tipWidth + gap && tipHeight + margin * 2 <= vh,
    };
    let order;
    if (rect.top < 110) {
      order = ['bottom', 'right', 'left', 'top'];
    } else if (rect.bottom > vh - 110) {
      order = ['top', 'right', 'left', 'bottom'];
    } else {
      const sideOrder = spaceRight >= spaceLeft ? ['right', 'left'] : ['left', 'right'];
      order = [...sideOrder, 'bottom', 'top'];
    }
    let side = order.find((candidate) => fits[candidate]);
    if (!side) side = spaceAbove >= spaceBelow ? 'top' : 'bottom';

    let tipLeft;
    let tipTop;
    if (side === 'left' || side === 'right') {
      tipLeft = side === 'left' ? rect.left - gap - tipWidth : rect.right + gap;
      tipTop = rect.top + rect.height / 2 - tipHeight / 2;
    } else {
      tipLeft = rect.left + rect.width / 2 - tipWidth / 2;
      tipTop = side === 'top' ? rect.top - gap - tipHeight : rect.bottom + gap;
    }
    tipLeft = Math.max(margin, Math.min(tipLeft, vw - tipWidth - margin));
    tipTop = Math.max(margin, Math.min(tipTop, vh - tipHeight - margin));
    tip.style.left = tipLeft + 'px';
    tip.style.top = tipTop + 'px';

    let arrowLeft;
    let arrowTop;
    if (side === 'left') {
      arrowLeft = rect.left - 6 - arrowSize;
      arrowTop = rect.top + rect.height / 2 - arrowSize / 2;
    } else if (side === 'right') {
      arrowLeft = rect.right + 6;
      arrowTop = rect.top + rect.height / 2 - arrowSize / 2;
    } else {
      arrowLeft = rect.left + rect.width / 2 - arrowSize / 2;
      arrowTop = side === 'top' ? rect.top - 6 - arrowSize : rect.bottom + 6;
    }
    arrowLeft = Math.max(8, Math.min(arrowLeft, vw - arrowSize - 8));
    arrowTop = Math.max(8, Math.min(arrowTop, vh - arrowSize - 8));
    arrow.style.left = arrowLeft + 'px';
    arrow.style.top = arrowTop + 'px';
    arrow.classList.toggle('is-up', side === 'bottom');
    arrow.classList.toggle('is-left', side === 'right');
    arrow.classList.toggle('is-right', side === 'left');
  }

  function activate(element) {
    currentTarget = element;
    setPhase('active');
    show(ring, true);
    show(arrow, true);
    show(tip, true);
    if (currentStep.expect === 'click') {
      clickHandler = () => {
        advance(true);
      };
      element.addEventListener('click', clickHandler, true);
    }
    const rect = element.getBoundingClientRect();
    const fullyVisible =
      rect.top >= 16 && rect.bottom <= window.innerHeight - 16 && rect.left >= 0 && rect.right <= window.innerWidth;
    if (!fullyVisible) {
      try {
        element.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
      } catch (error) {
        element.scrollIntoView();
      }
    }
    place();
    const activatedTarget = element;
    setTimeout(() => {
      if (phase === 'active' && currentTarget === activatedTarget) place();
    }, 120);
  }

  function showMissing(index, message) {
    if (stepIndex !== index) return;
    cleanupCurrent();
    currentStep = TOUR.steps[index];
    if (stepIndex !== index) return;
    setPhase('missing');
    kicker.textContent = 'SWARM TOUR';
    hint.textContent = message;
    nextBtn.style.display = 'none';
    retryBtn.style.display = 'inline-block';
    exitBtn.style.marginLeft = '0';
    show(ring, false);
    show(arrow, false);
    show(tip, true);
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const tipWidth = tip.offsetWidth;
    const tipHeight = tip.offsetHeight;
    tip.style.left = Math.max(8, Math.round((vw - tipWidth) / 2)) + 'px';
    tip.style.top = Math.max(8, Math.round((vh - tipHeight) / 2)) + 'px';
  }

  function showStep(index) {
    cleanupCurrent();
    hideAll();
    if (index >= TOTAL) {
      complete();
      return;
    }
    setStep(index);
    saveIndex(index);
    currentStep = TOUR.steps[index];
    setPhase('searching');
    kicker.textContent =
      'STEP ' + (index + 1) + ' OF ' + TOTAL + ' · ' + (EXPECT_LABEL[currentStep.expect] || 'CONTINUE').toUpperCase();
    hint.textContent = currentStep.hint;
    nextBtn.style.display = currentStep.expect === 'click' ? 'none' : 'inline-block';
    retryBtn.style.display = 'none';
    exitBtn.style.marginLeft = currentStep.expect === 'click' ? 'auto' : '0';
    tip.classList.remove('s-shake');

    const generation = ++searchGeneration;
    const startedAt = Date.now();
    const step = currentStep;
    const waitTimer = setTimeout(() => {
      if (phase === 'searching' && stepIndex === index && generation === searchGeneration) {
        showToast('Waiting for the page…');
      }
    }, 600);

    const tick = () => {
      if (phase !== 'searching' || stepIndex !== index || generation !== searchGeneration) {
        clearTimeout(waitTimer);
        return;
      }
      let found = null;
      try {
        found = document.querySelector(step.target);
      } catch (error) {
        clearTimeout(waitTimer);
        hideToast();
        showMissing(index, 'This selector is not valid CSS: ' + step.target);
        return;
      }
      if (found && isVisible(found)) {
        clearTimeout(waitTimer);
        hideToast();
        activate(found);
        return;
      }
      if (Date.now() - startedAt >= SEARCH_TIMEOUT_MS) {
        clearTimeout(waitTimer);
        hideToast();
        showMissing(index, "Couldn't find this element on the page: " + step.target);
        return;
      }
      searchTimer = setTimeout(tick, 120);
    };
    tick();
  }

  function complete() {
    cleanupCurrent();
    saveIndex(TOTAL);
    setStep(TOTAL);
    setPhase('complete');
    hideAll();
    showToast('Tour complete', 3500);
  }

  function advance(fromClick) {
    if (!currentStep) return;
    const nextIndex = stepIndex + 1;
    cleanupCurrent();
    saveIndex(nextIndex);
    setStep(nextIndex);
    hideAll();
    if (nextIndex >= TOTAL) {
      complete();
      return;
    }
    if (fromClick) {
      setPhase('searching');
      host.dataset.swarmStep = String(nextIndex);
      setTimeout(() => {
        if (phase === 'searching' && stepIndex === nextIndex) showStep(nextIndex);
      }, 350);
    } else {
      showStep(nextIndex);
    }
  }

  function exitTour() {
    cleanupCurrent();
    clearIndex();
    hideAll();
    setPhase('idle');
  }

  nextBtn.addEventListener('click', () => {
    if (phase !== 'active' || !currentStep) return;
    if (currentStep.expect === 'type') {
      let filled = false;
      if (currentTarget) {
        if ('value' in currentTarget) {
          filled = String(currentTarget.value || '').trim() !== '';
        } else {
          filled = String(currentTarget.textContent || '').trim() !== '';
        }
      }
      if (!filled) {
        hint.textContent = 'Fill this field first, then press Next.';
        tip.classList.remove('s-shake');
        void tip.offsetWidth;
        tip.classList.add('s-shake');
        return;
      }
    }
    advance(false);
  });

  retryBtn.addEventListener('click', () => {
    showStep(stepIndex);
  });

  exitBtn.addEventListener('click', exitTour);

  window.addEventListener(
    'keydown',
    (event) => {
      if (event.key === 'Escape' && phase === 'active') exitTour();
    },
    true
  );

  window.addEventListener('resize', () => {
    if (phase === 'active') place();
  });
  window.addEventListener(
    'scroll',
    () => {
      if (phase === 'active') place();
    },
    true
  );

  setInterval(() => {
    if (phase !== 'active' || !currentTarget) return;
    if (!currentTarget.isConnected) {
      const index = stepIndex;
      cleanupCurrent();
      showStep(index);
      return;
    }
    place();
  }, 100);

  function start() {
    showStep(stepIndex);
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', start, { once: true });
  } else {
    start();
  }
})();
