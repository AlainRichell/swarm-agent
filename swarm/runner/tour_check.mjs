#!/usr/bin/env node
// SWARM tour checker: drives a local Chrome/Edge over the DevTools protocol.
// No npm dependencies. Two modes:
//   direct: walks the tour against the raw app.
//   proxy:  walks the tour through `swarm serve`, checking the overlay state,
//           hint text, Next buttons, navigation memory, and completion.

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

function parseArgs(argv) {
  const options = { tour: null, vars: null, proxy: null, browser: null, timeoutMs: 15000 };
  for (let index = 0; index < argv.length; index += 1) {
    const flag = argv[index];
    const value = argv[index + 1];
    if (flag === '--tour') {
      options.tour = value;
      index += 1;
    } else if (flag === '--vars') {
      options.vars = value;
      index += 1;
    } else if (flag === '--proxy') {
      options.proxy = value;
      index += 1;
    } else if (flag === '--browser') {
      options.browser = value;
      index += 1;
    } else if (flag === '--timeout-ms') {
      options.timeoutMs = Number(value);
      index += 1;
    } else {
      throw new Error(`unknown argument: ${flag}`);
    }
  }
  if (!options.tour) throw new Error('missing --tour <path>');
  if (!Number.isFinite(options.timeoutMs) || options.timeoutMs <= 0) {
    throw new Error('--timeout-ms must be a positive number');
  }
  return options;
}

function findBrowser(override) {
  const candidates = [];
  if (override) candidates.push(override);
  if (process.env.SWARM_BROWSER) candidates.push(process.env.SWARM_BROWSER);
  if (process.platform === 'win32') {
    const programFiles = process.env.ProgramFiles || 'C:/Program Files';
    const programFiles86 = process.env['ProgramFiles(x86)'] || 'C:/Program Files (x86)';
    const localAppData = process.env.LOCALAPPDATA || '';
    candidates.push(
      `${programFiles}/Google/Chrome/Application/chrome.exe`,
      `${programFiles86}/Google/Chrome/Application/chrome.exe`,
      `${programFiles}/Microsoft/Edge/Application/msedge.exe`,
      `${programFiles86}/Microsoft/Edge/Application/msedge.exe`,
      localAppData ? `${localAppData}/Google/Chrome/Application/chrome.exe` : '',
      localAppData ? `${localAppData}/Microsoft/Edge/Application/msedge.exe` : ''
    );
  } else if (process.platform === 'darwin') {
    candidates.push(
      '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
      '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge',
      '/Applications/Chromium.app/Contents/MacOS/Chromium'
    );
  } else {
    candidates.push(
      '/usr/bin/google-chrome',
      '/usr/bin/google-chrome-stable',
      '/usr/bin/chromium',
      '/usr/bin/chromium-browser',
      '/usr/bin/microsoft-edge',
      '/snap/bin/chromium'
    );
  }
  return candidates.filter(Boolean).find((candidate) => existsSync(candidate)) || null;
}

class CDP {
  constructor(webSocketUrl) {
    this.webSocketUrl = webSocketUrl;
    this.socket = null;
    this.nextId = 0;
    this.pending = new Map();
  }

  async open() {
    await new Promise((resolve, reject) => {
      const socket = new WebSocket(this.webSocketUrl);
      this.socket = socket;
      socket.addEventListener('open', () => resolve(), { once: true });
      socket.addEventListener(
        'error',
        () => reject(new Error('could not open the browser DevTools WebSocket')),
        { once: true }
      );
    });
    this.socket.addEventListener('message', (event) => {
      let message;
      try {
        message = JSON.parse(typeof event.data === 'string' ? event.data : String(event.data));
      } catch {
        return;
      }
      if (message.id === undefined) return;
      const entry = this.pending.get(message.id);
      if (!entry) return;
      this.pending.delete(message.id);
      if (message.error) {
        entry.reject(new Error(message.error.message || JSON.stringify(message.error)));
      } else {
        entry.resolve(message.result || {});
      }
    });
    this.socket.addEventListener('close', () => {
      for (const [, entry] of this.pending) entry.reject(new Error('browser connection closed'));
      this.pending.clear();
    });
  }

  send(method, params = {}) {
    const id = (this.nextId += 1);
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      try {
        this.socket.send(JSON.stringify({ id, method, params }));
      } catch (error) {
        this.pending.delete(id);
        reject(error);
      }
    });
  }

  close() {
    if (this.socket) {
      try {
        this.socket.close();
      } catch {
        /* ignore */
      }
    }
  }
}

async function evaluate(cdp, expression) {
  const response = await cdp.send('Runtime.evaluate', {
    expression,
    returnByValue: true,
    awaitPromise: true,
  });
  if (response.exceptionDetails) {
    const details = response.exceptionDetails;
    throw new Error(details.exception?.description || details.text || 'page evaluation failed');
  }
  return response.result ? response.result.value : undefined;
}

async function waitFor(check, timeoutMs, description, intervalMs = 120) {
  const startedAt = Date.now();
  let lastError = null;
  while (Date.now() - startedAt < timeoutMs) {
    try {
      const value = await check();
      if (value) return value;
    } catch (error) {
      lastError = error;
    }
    await sleep(intervalMs);
  }
  const suffix = lastError ? ` (${lastError.message})` : '';
  throw new Error(`timed out waiting for ${description}${suffix}`);
}

async function locateTarget(cdp, selector, { scroll = true } = {}) {
  const expression = `(() => {
    const el = document.querySelector(${JSON.stringify(selector)});
    if (!el) return null;
    const style = getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden') return null;
    let rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    if (${scroll ? 'true' : 'false'} && (rect.top < 24 || rect.bottom > window.innerHeight - 24 || rect.left < 0 || rect.right > window.innerWidth)) {
      el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
      rect = el.getBoundingClientRect();
    }
    return {
      x: rect.left + rect.width / 2,
      y: rect.top + rect.height / 2,
      width: rect.width,
      height: rect.height,
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight
    };
  })()`;
  return evaluate(cdp, expression);
}

function clamp(value, low, high) {
  return Math.max(low, Math.min(high, value));
}

async function prepareTarget(cdp, selector) {
  const first = await locateTarget(cdp, selector, { scroll: true });
  if (!first) throw new Error(`target not found or not visible: ${selector}`);
  await sleep(90);
  const refreshed = (await locateTarget(cdp, selector, { scroll: false })) || first;
  return {
    ...refreshed,
    x: clamp(refreshed.x, 1, refreshed.viewportWidth - 1),
    y: clamp(refreshed.y, 1, refreshed.viewportHeight - 1),
  };
}

async function clickAt(cdp, x, y) {
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
  await cdp.send('Input.dispatchMouseEvent', {
    type: 'mousePressed',
    x,
    y,
    button: 'left',
    buttons: 1,
    clickCount: 1,
  });
  await cdp.send('Input.dispatchMouseEvent', {
    type: 'mouseReleased',
    x,
    y,
    button: 'left',
    buttons: 0,
    clickCount: 1,
  });
}

function lookupValue(variables, step) {
  const has = (key) => Object.prototype.hasOwnProperty.call(variables, key);
  const key = step.id && has(step.id) ? step.id : has(step.target) ? step.target : null;
  if (key === null) return null;
  const value = variables[key];
  if (value === null || value === undefined) return null;
  const text = String(value);
  return text.length > 0 ? text : null;
}

async function readTypedValue(cdp, selector) {
  return evaluate(
    cdp,
    `(() => {
      const el = document.querySelector(${JSON.stringify(selector)});
      return el && typeof el.value === 'string' ? el.value : null;
    })()`
  );
}

async function overlayInfo(cdp) {
  return evaluate(
    cdp,
    `(() => {
      const host = document.getElementById('swarm-tour-root');
      if (!host || !host.shadowRoot) return null;
      const root = host.shadowRoot;
      const rectOf = (el) => {
        if (!el) return null;
        const style = getComputedStyle(el);
        const r = el.getBoundingClientRect();
        return {
          x: r.left + r.width / 2,
          y: r.top + r.height / 2,
          width: r.width,
          height: r.height,
          visible: r.width > 0 && r.height > 0 && style.display !== 'none' && style.visibility !== 'hidden'
        };
      };
      const hintEl = root.querySelector('[data-swarm-hint]');
      const kickerEl = root.querySelector('[data-swarm-kicker]');
      return {
        state: host.dataset.swarmState || '',
        step: host.dataset.swarmStep === undefined || host.dataset.swarmStep === '' ? -1 : Number(host.dataset.swarmStep),
        hint: hintEl ? hintEl.textContent : '',
        kicker: kickerEl ? kickerEl.textContent : '',
        next: rectOf(root.querySelector('[data-swarm-next]')),
        retry: rectOf(root.querySelector('[data-swarm-retry]')),
        exit: rectOf(root.querySelector('[data-swarm-exit]'))
      };
    })()`
  );
}

async function clickOverlayControl(cdp, controlSelector, label) {
  const point = await evaluate(
    cdp,
    `(() => {
      const host = document.getElementById('swarm-tour-root');
      const root = host && host.shadowRoot;
      const el = root && root.querySelector(${JSON.stringify(controlSelector)});
      if (!el) return null;
      const style = getComputedStyle(el);
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0 || style.display === 'none' || style.visibility === 'hidden') return null;
      return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
    })()`
  );
  if (!point) throw new Error(`overlay ${label} control is not visible`);
  await clickAt(cdp, point.x, point.y);
}

async function runDirect(cdp, tour, variables, timeoutMs, report) {
  await cdp.send('Page.navigate', { url: tour.start });
  for (let index = 0; index < tour.steps.length; index += 1) {
    const stepStarted = Date.now();
    const step = tour.steps[index];
    report.step = index;
    report.stepId = step.id || null;
    report.selector = step.target;

    await waitFor(
      async () => (await locateTarget(cdp, step.target, { scroll: false })) !== null,
      timeoutMs,
      `step ${index + 1}: target ${step.target}`
    );

    if (step.expect === 'click') {
      const point = await prepareTarget(cdp, step.target);
      await clickAt(cdp, point.x, point.y);
      await sleep(140);
    } else if (step.expect === 'type') {
      const value = lookupValue(variables, step);
      if (value === null) {
        throw new Error(
          `no --vars value for type step ${index + 1} (${step.id || step.target}); add it to the vars file`
        );
      }
      const point = await prepareTarget(cdp, step.target);
      await clickAt(cdp, point.x, point.y);
      await sleep(80);
      await cdp.send('Input.insertText', { text: value });
      await sleep(120);
      const typed = await readTypedValue(cdp, step.target);
      if (!typed) throw new Error(`type step ${index + 1} did not accept text in ${step.target}`);
    } else {
      await sleep(60);
    }
    report.completed = index + 1;
    report.stepTimes.push([index + 1, Date.now() - stepStarted]);
  }
}

async function runProxy(cdp, tour, variables, timeoutMs, proxyUrl, report) {
  await cdp.send('Page.navigate', { url: proxyUrl });
  const lastIndex = tour.steps.length - 1;
  for (let index = 0; index < tour.steps.length; index += 1) {
    const step = tour.steps[index];
    report.step = index;
    report.stepId = step.id || null;
    report.selector = step.target;

    await waitFor(
      async () => {
        const info = await overlayInfo(cdp);
        if (!info || info.state !== 'active' || info.step !== index) return null;
        if (!info.hint.includes(step.hint)) return null;
        return info;
      },
      timeoutMs,
      `overlay step ${index + 1}/${tour.steps.length} (${step.expect})`
    );

    if (step.expect === 'click') {
      const point = await prepareTarget(cdp, step.target);
      await clickAt(cdp, point.x, point.y);
      await sleep(150);
      if (index === lastIndex) await sleep(600);
    } else if (step.expect === 'type') {
      const value = lookupValue(variables, step);
      if (value === null) {
        throw new Error(
          `no --vars value for type step ${index + 1} (${step.id || step.target}); add it to the vars file`
        );
      }
      const point = await prepareTarget(cdp, step.target);
      await clickAt(cdp, point.x, point.y);
      await sleep(80);
      await cdp.send('Input.insertText', { text: value });
      await sleep(100);
      const typed = await readTypedValue(cdp, step.target);
      if (!typed) throw new Error(`type step ${index + 1} did not accept text in ${step.target}`);
      await clickOverlayControl(cdp, '[data-swarm-next]', 'Next');
      await sleep(120);
    } else {
      const point = await prepareTarget(cdp, step.target);
      if (!point) throw new Error(`target not found or not visible: ${step.target}`);
      await clickOverlayControl(cdp, '[data-swarm-next]', 'Next');
      await sleep(120);
    }
    report.completed = index + 1;
  }

  if (tour.steps[lastIndex].expect !== 'click') {
    await waitFor(
      async () => {
        const info = await overlayInfo(cdp);
        return info && info.state === 'complete' ? info : null;
      },
      timeoutMs,
      'overlay completion state'
    );
  }
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  const tour = JSON.parse(readFileSync(options.tour, 'utf8'));
  const variables = options.vars ? JSON.parse(readFileSync(options.vars, 'utf8')) : {};
  if (variables === null || typeof variables !== 'object' || Array.isArray(variables)) {
    throw new Error('--vars must contain a JSON object');
  }
  if (!tour || typeof tour.start !== 'string' || !Array.isArray(tour.steps)) {
    throw new Error('tour file does not look like a SWARM tour');
  }
  const mode = options.proxy ? 'proxy' : 'direct';
  const startedAt = Date.now();
  const timings = {};
  const report = { completed: 0, step: null, stepId: null, selector: null, stepTimes: [] };
  let cdp = null;
  let child = null;
  let profileDir = null;
  let browserPath = null;

  try {
    browserPath = findBrowser(options.browser);
    if (!browserPath) {
      throw new Error(
        'no Chrome/Chromium/Edge found; pass --browser <path> or set SWARM_BROWSER'
      );
    }
    profileDir = mkdtempSync(join(tmpdir(), 'swarm-check-'));
    const childArgs = [
      '--headless=new',
      '--remote-debugging-port=0',
      `--user-data-dir=${profileDir}`,
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-extensions',
      '--disable-background-networking',
      '--disable-sync',
      '--disable-translate',
      '--mute-audio',
      '--hide-scrollbars',
      '--window-size=1280,900',
      'about:blank',
    ];
    child = spawn(browserPath, childArgs, { stdio: ['ignore', 'ignore', 'pipe'], windowsHide: true });
    let stderrTail = '';
    child.stderr.on('data', (chunk) => {
      stderrTail = (stderrTail + chunk.toString()).slice(-3000);
    });
    timings.spawned = Date.now() - startedAt;

    const portFile = join(profileDir, 'DevToolsActivePort');
    const portDeadline = Date.now() + 15000;
    let portInfo = null;
    while (Date.now() < portDeadline) {
      if (existsSync(portFile)) {
        const lines = readFileSync(portFile, 'utf8').split(/\r?\n/).filter(Boolean);
        if (lines.length >= 2) {
          portInfo = { port: Number(lines[0]) };
          break;
        }
      }
      if (child.exitCode !== null) {
        throw new Error(
          `browser exited before opening its debugging port${stderrTail ? ': ' + stderrTail.trim() : ''}`
        );
      }
      await sleep(100);
    }
    if (!portInfo) {
      throw new Error(`timed out waiting for the browser debugging port${stderrTail ? ': ' + stderrTail.trim() : ''}`);
    }
    timings.port_ready = Date.now() - startedAt;

    let pageTarget = null;
    for (let attempt = 0; attempt < 50 && !pageTarget; attempt += 1) {
      try {
        const response = await fetch(`http://127.0.0.1:${portInfo.port}/json/list`);
        const targets = await response.json();
        pageTarget = targets.find((target) => target.type === 'page' && target.webSocketDebuggerUrl) || null;
      } catch {
        pageTarget = null;
      }
      if (!pageTarget) await sleep(100);
    }
    if (!pageTarget) {
      try {
        const response = await fetch(`http://127.0.0.1:${portInfo.port}/json/new?about:blank`, {
          method: 'PUT',
        });
        pageTarget = await response.json();
      } catch {
        pageTarget = null;
      }
    }
    if (!pageTarget || !pageTarget.webSocketDebuggerUrl) {
      throw new Error('browser did not expose a page target');
    }

    cdp = new CDP(pageTarget.webSocketDebuggerUrl);
    await cdp.open();
    await cdp.send('Page.enable');
    await cdp.send('Runtime.enable');
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width: 1280,
      height: 900,
      deviceScaleFactor: 1,
      mobile: false,
    });
    timings.ready = Date.now() - startedAt;

    if (mode === 'proxy') {
      await runProxy(cdp, tour, variables, options.timeoutMs, options.proxy, report);
    } else {
      await runDirect(cdp, tour, variables, options.timeoutMs, report);
    }
    timings.completed = Date.now() - startedAt;
    timings.steps = report.stepTimes;

    return {
      ok: true,
      mode,
      tour: tour.id,
      steps: tour.steps.length,
      steps_completed: report.completed,
      browser: browserPath,
      duration_ms: Date.now() - startedAt,
      timings_ms: timings,
    };
  } catch (error) {
    return {
      ok: false,
      mode,
      tour: tour.id,
      error: String(error && error.message ? error.message : error),
      step: report.step === null ? null : report.step + 1,
      step_id: report.stepId,
      selector: report.selector,
      steps_completed: report.completed,
      browser: browserPath,
      duration_ms: Date.now() - startedAt,
      timings_ms: timings,
    };
  } finally {
    if (cdp) cdp.close();
    if (child && child.exitCode === null) {
      try {
        child.kill();
      } catch {
        /* ignore */
      }
      await sleep(250);
      if (child.exitCode === null) {
        if (process.platform === 'win32') {
          spawnSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], {
            stdio: 'ignore',
            windowsHide: true,
          });
        } else {
          try {
            child.kill('SIGKILL');
          } catch {
            /* ignore */
          }
        }
      }
    }
    if (profileDir) {
      await sleep(150);
      try {
        rmSync(profileDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
      } catch {
        /* temp profile cleanup is best-effort */
      }
    }
  }
}

let result;
try {
  result = await main();
} catch (error) {
  result = { ok: false, mode: null, error: String(error && error.message ? error.message : error) };
}
process.stdout.write(JSON.stringify(result) + '\n', () => {
  process.exit(result.ok ? 0 : 1);
});
