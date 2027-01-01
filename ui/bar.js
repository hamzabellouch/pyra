(function () {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  const shell = document.getElementById("shell");
  const dots = document.getElementById("capsule-dots");
  const capLabel = document.getElementById("capsule-label");
  const capChev = document.getElementById("capsule-chev");
  const capArt = document.getElementById("cap-art");
  const capTrack = document.getElementById("cap-track");
  const capWaves = document.getElementById("cap-waves");
  const capMediaTimer = document.getElementById("cap-media-timer");
  const capTimerRing = document.getElementById("cap-timer-ring");
  const capTimerLabel = document.getElementById("cap-timer-label");
  const capTimerDigits = document.getElementById("cap-timer-digits");
  const peekDot = document.getElementById("peek-live-dot");

  const strip = document.getElementById("sites-strip");
  const npContent = document.getElementById("np-content");
  const tmContent = document.getElementById("tm-content");
  const toolsContent = document.getElementById("tools-content");
  const shelfContent = document.getElementById("shelf-content");
  const capToast = document.getElementById("cap-toast");
  const segTabs = document.getElementById("seg-tabs");
  const segPill = document.getElementById("seg-pill");
  const tabMediaBtn = document.getElementById("tab-media");
  const tabSitesBtn = document.getElementById("tab-sites");
  const tabShelfBtn = document.getElementById("tab-shelf");
  const tabTimerBtn = document.getElementById("tab-timer");
  const tabToolsBtn = document.getElementById("tab-tools");
  const panelMedia = document.getElementById("panel-media");
  const panelSites = document.getElementById("panel-sites");
  const panelShelf = document.getElementById("panel-shelf");
  const panelTimer = document.getElementById("panel-timer");
  const panelTools = document.getElementById("panel-tools");

  const urlForm = document.getElementById("url-form");
  const urlInput = document.getElementById("url-input");
  const urlGo = document.getElementById("url-go");
  const btnAdd = document.getElementById("btn-add");
  const btnSettings = document.getElementById("btn-settings");
  const btnQuit = document.getElementById("btn-quit");
  const settingsView = document.getElementById("settings-view");
  const dropIcon = document.getElementById("drop-icon");
  const dropLabel = document.getElementById("drop-label");
  dropIcon.innerHTML = Icons.plus;

  let stage = "peek";
  let activeTab = "sites"; // "media" | "sites" | "timer"
  let userPickedTab = false;
  let config = null;
  let meta = {
    version: "0.0.4-beta",
    platform: "",
    config_path: "config.json",
    monitors: [],
    cache_base: "http://pyra-cache.localhost/",
  };

  window.resolveMediaSrc = function (src) {
    if (!src) return "";
    if (src.startsWith("cache:")) {
      return `${meta.cache_base || "http://pyra-cache.localhost/"}${src.slice(6)}`;
    }
    return src;
  };
  let updateState = { checking: false, installing: false, installError: "", result: null };
  let settingsDraft = null;
  let autostartDraft = false;
  let media = { active: false, playing: false, title: "", artist: "", app: "", position_ms: 0, duration_ms: 0, thumbnail: null };
  let lastAudioLevels = null;
  let mediaBannerTrackKey = "";
  let mediaBannerActive = false;
  let mediaBannerTimer = null;

  const MEDIA_BANNER_DURATION_MS = 4500;

  function clearMediaBanner() {
    if (mediaBannerTimer) {
      clearTimeout(mediaBannerTimer);
      mediaBannerTimer = null;
    }
    mediaBannerTrackKey = "";
    if (mediaBannerActive) {
      mediaBannerActive = false;
      updateBodyActivityClasses();
      if (!userPickedTab) syncTab();
    }
  }

  function triggerMediaBannerIfNew(identityKey) {
    if (!identityKey) {
      clearMediaBanner();
      return;
    }
    if (identityKey === mediaBannerTrackKey) return;
    mediaBannerTrackKey = identityKey;
    if (mediaBannerTimer) {
      clearTimeout(mediaBannerTimer);
      mediaBannerTimer = null;
    }
    mediaBannerActive = true;
    updateBodyActivityClasses();
    if (!userPickedTab) syncTab();
    mediaBannerTimer = setTimeout(() => {
      mediaBannerTimer = null;
      mediaBannerActive = false;
      updateBodyActivityClasses();
      if (!userPickedTab) syncTab();
    }, MEDIA_BANNER_DURATION_MS);
  }
  let seeking = false;
  let autostart = false;
  let taskbarColor = { r: 28, g: 28, b: 28, is_light: false };
  let lastColor = "";
  let toastTimeout = null;
  let shelfItems = [];

  // Local Countdown / Pomodoro Timer state
  let timer = {
    label: "",
    totalMs: 25 * 60 * 1000,
    remainingMs: 25 * 60 * 1000,
    running: false,
    finished: false,
    endAt: 0,
    intervalId: null,
    selectedMins: 25,
    customH: "",
    customM: "",
    customS: "",
  };

  capChev.innerHTML = Icons.chevronDown;
  urlGo.innerHTML = Icons.search;
  btnAdd.innerHTML = Icons.plus;
  btnSettings.innerHTML = Icons.settings;
  btnQuit.innerHTML = Icons.power;

  function getLang() {
    const l = config?.language;
    return l === "ar" || l === "fr" || l === "en" ? l : "en";
  }

  function t(key) {
    const lang = getLang();
    return window.I18N[lang][key] || window.I18N.en[key] || key;
  }

  function esc(str) {
    return String(str ?? "").replace(/[&<>"']/g, (c) => (
      { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]
    ));
  }

  function fmtTime(ms) {
    const total = Math.max(0, Math.floor((ms || 0) / 1000));
    const m = Math.floor(total / 60);
    const s = total % 60;
    return `${m}:${String(s).padStart(2, "0")}`;
  }

  function fmtCountdown(ms) {
    const total = Math.max(0, Math.ceil((ms || 0) / 1000));
    const h = Math.floor(total / 3600);
    const m = Math.floor((total % 3600) / 60);
    const s = total % 60;
    if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }

  function ringSvg(size, stroke, progress, color, idPrefix = "") {
    const r = (size - stroke) / 2;
    const c = 2 * Math.PI * r;
    const offset = c * (1 - Math.max(0, Math.min(1, progress)));
    const arcAttr = idPrefix ? ` id="${idPrefix}-arc" data-c="${c}"` : "";
    return `<svg width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" style="transform:rotate(-90deg);">
      <circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="rgba(255,255,255,0.14)" stroke-width="${stroke}" />
      <circle${arcAttr} cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="${color}" stroke-width="${stroke}" stroke-linecap="round"
        stroke-dasharray="${c}" stroke-dashoffset="${offset}" style="transition:stroke-dashoffset 260ms linear;" />
    </svg>`;
  }

  function updateRingNode(container, size, stroke, progress, color, idPrefix) {
    if (!container) return;
    let arc = document.getElementById(`${idPrefix}-arc`);
    if (!arc || !container.contains(arc)) {
      container.innerHTML = ringSvg(size, stroke, progress, color, idPrefix);
      return;
    }
    const c = Number(arc.dataset.c) || (2 * Math.PI * ((size - stroke) / 2));
    const offset = c * (1 - Math.max(0, Math.min(1, progress)));
    arc.setAttribute("stroke", color);
    arc.setAttribute("stroke-dashoffset", String(offset));
  }

  function playGentleChime() {
    try {
      const ctx = new (window.AudioContext || window.webkitAudioContext)();
      const notes = [523.25, 659.25, 783.99]; // C5 -> E5 -> G5 soft harmonic triad
      notes.forEach((freq, i) => {
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = "sine";
        osc.frequency.value = freq;
        const t0 = ctx.currentTime + i * 0.16;
        gain.gain.setValueAtTime(0.0001, t0);
        gain.gain.exponentialRampToValueAtTime(0.14, t0 + 0.03);
        gain.gain.exponentialRampToValueAtTime(0.0001, t0 + 0.85);
        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.start(t0);
        osc.stop(t0 + 0.9);
      });
      setTimeout(() => {
        ctx.close().catch(() => {});
      }, 1600);
    } catch {}
  }

  function isTimerLive() {
    return timer.running || timer.finished;
  }

  function normalizeUrl(raw) {
    const s = (raw || "").trim();
    if (!s) return "";
    if (/^https?:\/\//i.test(s)) return s;
    if (s.includes(".") && !s.includes(" ")) return "https://" + s;
    return "https://www.google.com/search?q=" + encodeURIComponent(s);
  }

  function hasMedia() {
    return !!(config?.show_media !== false && media?.active);
  }

  let pillReady = false;
  let lastLang = null;

  function updateSegPill(animate = true) {
    if (!segPill || !segTabs || stage !== "expanded") return;
    const activeBtn = segTabs.querySelector(".seg-btn.active");
    if (!activeBtn) {
      segPill.style.opacity = "0";
      return;
    }
    const w = activeBtn.offsetWidth;
    const x = activeBtn.offsetLeft;
    if (w <= 0) return;

    const shouldSnap = !animate || !pillReady;
    if (shouldSnap) segPill.classList.add("no-anim");
    segPill.style.width = `${w}px`;
    segPill.style.transform = `translateX(${x}px)`;
    segPill.style.opacity = "1";
    if (shouldSnap) {
      void segPill.offsetWidth;
      segPill.classList.remove("no-anim");
      pillReady = true;
    }
  }

  function syncTab(snapPill = false) {
    if (!userPickedTab) {
      if (isTimerLive()) activeTab = "timer";
      else if (hasMedia() && mediaBannerActive) activeTab = "media";
      else activeTab = "sites";
    }
    tabMediaBtn.classList.toggle("active", activeTab === "media");
    tabSitesBtn.classList.toggle("active", activeTab === "sites");
    tabShelfBtn.classList.toggle("active", activeTab === "shelf");
    tabTimerBtn.classList.toggle("active", activeTab === "timer");
    tabToolsBtn.classList.toggle("active", activeTab === "tools");
    panelMedia.classList.toggle("active", activeTab === "media");
    panelSites.classList.toggle("active", activeTab === "sites");
    panelShelf.classList.toggle("active", activeTab === "shelf");
    panelTimer.classList.toggle("active", activeTab === "timer");
    panelTools.classList.toggle("active", activeTab === "tools");
    updateSegPill(!snapPill);
  }

  function updateBodyActivityClasses() {
    const mediaOn = hasMedia();
    const timerOn = isTimerLive();
    const showMediaBanner = mediaOn && mediaBannerActive;
    document.body.classList.toggle("has-media", mediaOn);
    document.body.classList.toggle("show-media-banner", showMediaBanner);
    document.body.classList.toggle("has-timer", timerOn);
    document.body.classList.toggle("timer-finished", timer.finished);
    document.body.classList.toggle("is-playing", mediaOn && !!media.playing);
    peekDot.classList.toggle("on", (mediaOn && !!media.playing) || timerOn);
    peekDot.classList.toggle("timer-mode", timerOn && !(mediaOn && !!media.playing));

    if (config) {
      const baseCapW = config.capsule_width ?? 210;
      let effW = baseCapW;
      if (showMediaBanner && timerOn) effW = Math.max(baseCapW, 308);
      else if (showMediaBanner) effW = Math.max(baseCapW, 264);
      else if (timerOn) effW = Math.max(baseCapW, timer.label.trim() ? 236 : 164);
      document.documentElement.style.setProperty("--cap-w", `${effW}px`);
    }
  }

  function applyThemeAndStage(prevStage) {
    if (!config) return;
    const lang = getLang();
    const useTaskbar = !!config.match_taskbar_color;
    const isLight = useTaskbar ? !!taskbarColor.is_light : config.theme === "light";
    document.body.classList.toggle("theme-light", isLight);
    document.body.classList.toggle("no-hover-glow", !config.hover_glow);
    document.body.classList.remove("stage-peek", "stage-capsule", "stage-expanded", "stage-settings");
    document.body.classList.add(`stage-${stage}`);
    document.documentElement.lang = lang;
    document.documentElement.dir = window.I18N[lang].dir;

    const rs = document.documentElement.style;
    const capH = config.capsule_height ?? 34;
    const vis = Math.max(9, Math.round(capH * (config.peek_visible_ratio ?? 0.34)));
    rs.setProperty("--cap-h", `${capH}px`);
    rs.setProperty("--peek-shift", `${-(capH - vis)}px`);
    rs.setProperty("--top-off", `${config.top_offset ?? 6}px`);
    rs.setProperty("--exp-w", `${config.expanded_width ?? 580}px`);
    rs.setProperty("--exp-h", `${config.expanded_height ?? 142}px`);
    updateBodyActivityClasses();

    const op = Math.max(0.55, Math.min(0.98, config.opacity ?? 0.90));
    if (useTaskbar) {
      rs.setProperty("--surface", `rgba(${taskbarColor.r}, ${taskbarColor.g}, ${taskbarColor.b}, ${op})`);
    } else if (config.theme === "light") {
      rs.setProperty("--surface", `rgba(248, 249, 252, ${op})`);
    } else {
      rs.setProperty("--surface", `rgba(18, 20, 27, ${op})`);
    }

    if (prevStage && prevStage !== stage && stage === "expanded") {
      userPickedTab = false;
    }

    capLabel.textContent = t("capsuleLabel");
    tabMediaBtn.innerHTML = `${Icons.music}<span>${t("tabMedia")}</span>`;
    tabSitesBtn.innerHTML = `${Icons.app}<span>${t("tabSites")}</span>`;
    const sc = shelfItems.length;
    tabShelfBtn.innerHTML = `${Icons.folder}<span>${t("tabShelf")}</span>${sc > 0 ? `<b class="tab-count">${sc}</b>` : ""}`;
    tabTimerBtn.innerHTML = `${Icons.timer}<span>${t("tabTimer")}</span>`;
    tabToolsBtn.innerHTML = `${Icons.tools}<span>${t("tabTools")}</span>`;
    urlInput.placeholder = t("urlPlaceholder");
    urlGo.title = t("open");
    urlGo.setAttribute("aria-label", t("open"));
    btnAdd.title = t("addSite");
    btnSettings.title = t("settings");
    btnQuit.title = t("quit");
    dropLabel.textContent = t("dropTitle");
    const langChanged = lastLang !== null && lastLang !== lang;
    lastLang = lang;
    syncTab(langChanged);
    if (langChanged) requestAnimationFrame(() => updateSegPill(false));
  }

  let lastTimerBodyKey = "";
  let lastCapDigits = "";
  let lastCapLabel = "";
  let lastCapMediaTimerText = "";
  let lastCapMediaTimerColor = "";

  function updateTimerDisplay(force = false) {
    const timerLive = isTimerLive();
    const mediaOn = hasMedia();
    const bodyKey = `${mediaOn ? 1 : 0}|${mediaOn && !!media.playing ? 1 : 0}|${timerLive ? 1 : 0}|${timer.finished ? 1 : 0}|${timer.label.trim() ? 1 : 0}|${config?.capsule_width ?? 210}`;
    if (bodyKey !== lastTimerBodyKey) {
      lastTimerBodyKey = bodyKey;
      updateBodyActivityClasses();
    }

    // While tucked in Peek or Settings, skip ring/digit DOM writes entirely
    if (!force && (stage === "peek" || stage === "settings")) {
      return;
    }

    const progress = timer.totalMs > 0 ? timer.remainingMs / timer.totalMs : 0;
    const color = timer.finished ? "#30d158" : "#ff9f0a";
    const digits = timer.finished ? "00:00" : fmtCountdown(timer.remainingMs);
    const labelText = timer.finished
      ? (timer.label.trim() ? `${timer.label.trim()} · ${t("timerDone")}` : t("timerDone"))
      : (timer.label.trim() || "");

    // Capsule standalone timer (Dynamic Island Clock style) — mutate attributes instead of rebuilding SVG
    if (stage === "capsule" || force) {
      updateRingNode(capTimerRing, 20, 2.5, timer.finished ? 1 : progress, color, "cap-tm");
      if (labelText !== lastCapLabel) {
        lastCapLabel = labelText;
        capTimerLabel.textContent = labelText;
        capTimerLabel.style.display = labelText ? "inline" : "none";
      }
      if (digits !== lastCapDigits) {
        lastCapDigits = digits;
        capTimerDigits.textContent = digits;
      }

      // Compact badge inside media capsule when BOTH media + timer are active
      if (timerLive && mediaOn) {
        if (digits !== lastCapMediaTimerText || color !== lastCapMediaTimerColor) {
          lastCapMediaTimerText = digits;
          lastCapMediaTimerColor = color;
          capMediaTimer.innerHTML = `<span class="mini-t-dot" style="background:${color};"></span><span>${digits}</span>`;
        }
        capMediaTimer.style.display = "inline-flex";
      } else {
        capMediaTimer.style.display = "none";
      }
    }

    // Update live ring + digits inside expanded Timer panel without destroying focused input!
    if ((stage === "expanded" && activeTab === "timer") || force) {
      const ringEl = document.getElementById("tm-ring-svg");
      const digitsEl = document.getElementById("tm-big-digits");
      const subEl = document.getElementById("tm-sub-label");
      if (ringEl) updateRingNode(ringEl, 64, 5, timer.finished ? 1 : progress, color, "exp-tm");
      if (digitsEl && digitsEl.textContent !== digits) {
        digitsEl.textContent = digits;
        digitsEl.classList.toggle("has-hours", digits.length > 5);
      }
      const subText = timer.finished ? t("timerDone") : (timer.label.trim() || t("timerDefaultLabel"));
      if (subEl && subEl.textContent !== subText) subEl.textContent = subText;
    }
  }

  let lastTimerActiveSent = false;
  function syncTimerActiveToBackend() {
    const active = !!timer.running;
    if (active !== lastTimerActiveSent) {
      lastTimerActiveSent = active;
      invoke("set_timer_active", { active }).catch(() => {});
    }
  }

  let peekUnloadTimer = null;
  function cancelPeekUnload() {
    if (peekUnloadTimer) {
      clearTimeout(peekUnloadTimer);
      peekUnloadTimer = null;
    }
  }

  function schedulePeekUnload() {
    cancelPeekUnload();
    peekUnloadTimer = setTimeout(() => {
      peekUnloadTimer = null;
      if (stage !== "peek") return;
      // Release detached/hidden DOM trees & decoded base64 images so Blink/V8 stay tiny while tucked
      settingsView.innerHTML = "";
      toolsContent.innerHTML = "";
      shelfContent.innerHTML = "";
      npContent.innerHTML = "";
      tmContent.innerHTML = "";
      capArt.innerHTML = "";
      lastMediaKey = "";
      lastCapArtKey = "";
    }, 650);
  }

  function startTimerTick() {
    if (timer.intervalId) clearInterval(timer.intervalId);
    syncTimerActiveToBackend();
    timer.intervalId = setInterval(() => {
      if (!timer.running) return;
      const left = timer.endAt - Date.now();
      if (left <= 0) {
        timer.remainingMs = 0;
        timer.running = false;
        timer.finished = true;
        clearInterval(timer.intervalId);
        timer.intervalId = null;
        syncTimerActiveToBackend();
        playGentleChime();
        if (stage === "peek") {
          invoke("set_stage", { stage: "capsule" });
        }
        renderTimerPanel();
      } else {
        timer.remainingMs = left;
      }
      updateTimerDisplay();
    }, 250);
  }

  function renderTimerPanel() {
    const progress = timer.totalMs > 0 ? timer.remainingMs / timer.totalMs : 0;
    const color = timer.finished ? "#30d158" : "#ff9f0a";
    const digits = timer.finished ? "00:00" : fmtCountdown(timer.remainingMs);
    const presets = [5, 15, 25, 45];

    tmContent.innerHTML = `
      <div class="tm-ring-box">
        <div id="tm-ring-svg">${ringSvg(64, 5, timer.finished ? 1 : progress, color, "exp-tm")}</div>
        <div class="tm-ring-center">
          <span class="tm-digits ${digits.length > 5 ? "has-hours" : ""}" id="tm-big-digits">${digits}</span>
        </div>
      </div>
      <div class="tm-center">
        <input class="tm-label-input" id="tm-label" autocomplete="off" spellcheck="false" placeholder="${t("timerLabelPlaceholder")}" value="${esc(timer.label)}" />
        <div class="tm-presets">
          ${presets.map((m) => `
            <button class="tm-chip ${timer.selectedMins === m && !timer.running ? "active" : ""}" data-min="${m}">${m}${t("timerMinSuffix")}</button>
          `).join("")}
          <span class="tm-sep" aria-hidden="true"></span>
          <div class="tm-custom-group" dir="ltr">
            <label class="tm-unit-pill">
              <input class="tm-unit-input" id="tm-custom-h" type="text" inputmode="numeric" maxlength="2" autocomplete="off" value="${esc(timer.customH)}" aria-label="Hours" />
              <span class="tm-unit-lbl">H</span>
            </label>
            <label class="tm-unit-pill">
              <input class="tm-unit-input" id="tm-custom-m" type="text" inputmode="numeric" maxlength="2" autocomplete="off" value="${esc(timer.customM)}" aria-label="Minutes" />
              <span class="tm-unit-lbl">M</span>
            </label>
            <label class="tm-unit-pill">
              <input class="tm-unit-input" id="tm-custom-s" type="text" inputmode="numeric" maxlength="2" autocomplete="off" value="${esc(timer.customS)}" aria-label="Seconds" />
              <span class="tm-unit-lbl">S</span>
            </label>
          </div>
        </div>
      </div>
      <div class="tm-actions">
        <button class="np-btn" id="tm-reset" title="${t("timerReset")}">${Icons.reset}</button>
        <button class="np-btn primary ${timer.running ? "amber" : ""}" id="tm-toggle" title="${timer.running ? t("timerPause") : t("timerStart")}">
          ${timer.running ? Icons.pause : Icons.play}
        </button>
      </div>
    `;

    const labelEl = document.getElementById("tm-label");
    labelEl.onfocus = () => invoke("set_pinned", { pinned: true });
    labelEl.onblur = () => { if (stage !== "settings") invoke("set_pinned", { pinned: false }); };
    labelEl.oninput = () => {
      timer.label = labelEl.value;
      updateTimerDisplay();
    };

    const customH = document.getElementById("tm-custom-h");
    const customM = document.getElementById("tm-custom-m");
    const customS = document.getElementById("tm-custom-s");
    const customEls = [customH, customM, customS];

    const applyCustomTime = () => {
      const h = parseInt(customH.value, 10) || 0;
      const m = parseInt(customM.value, 10) || 0;
      const s = parseInt(customS.value, 10) || 0;
      timer.customH = customH.value;
      timer.customM = customM.value;
      timer.customS = customS.value;
      const totalSecs = h * 3600 + m * 60 + s;
      if (totalSecs <= 0) return;
      timer.selectedMins = 0;
      timer.running = false;
      timer.finished = false;
      if (timer.intervalId) { clearInterval(timer.intervalId); timer.intervalId = null; }
      timer.totalMs = totalSecs * 1000;
      timer.remainingMs = timer.totalMs;
      syncTimerActiveToBackend();
      tmContent.querySelectorAll("[data-min]").forEach((btn) => btn.classList.remove("active"));
      updateTimerDisplay();
    };

    customEls.forEach((el) => {
      el.onfocus = () => invoke("set_pinned", { pinned: true });
      el.onblur = () => {
        setTimeout(() => {
          const active = document.activeElement;
          const stillInTimer = active === labelEl || customEls.includes(active);
          if (!stillInTimer && stage !== "settings") invoke("set_pinned", { pinned: false });
        }, 0);
      };
      el.oninput = () => {
        const cleaned = el.value.replace(/\D/g, "").slice(0, 2);
        if (el.value !== cleaned) el.value = cleaned;
        applyCustomTime();
      };
      el.onkeydown = (e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          applyCustomTime();
          document.getElementById("tm-toggle")?.click();
        }
      };
    });

    tmContent.querySelectorAll("[data-min]").forEach((el) => {
      el.onclick = (e) => {
        e.stopPropagation();
        const m = Number(el.dataset.min);
        timer.selectedMins = m;
        timer.customH = "";
        timer.customM = "";
        timer.customS = "";
        timer.running = false;
        timer.finished = false;
        if (timer.intervalId) { clearInterval(timer.intervalId); timer.intervalId = null; }
        timer.totalMs = m * 60 * 1000;
        timer.remainingMs = timer.totalMs;
        syncTimerActiveToBackend();
        updateTimerDisplay();
        renderTimerPanel();
      };
    });

    document.getElementById("tm-toggle").onclick = (e) => {
      e.stopPropagation();
      if (timer.finished) {
        timer.finished = false;
        timer.remainingMs = timer.totalMs;
      }
      if (timer.running) {
        timer.running = false;
        timer.remainingMs = Math.max(0, timer.endAt - Date.now());
        if (timer.intervalId) { clearInterval(timer.intervalId); timer.intervalId = null; }
        syncTimerActiveToBackend();
      } else {
        if (timer.remainingMs <= 0) timer.remainingMs = timer.totalMs;
        timer.endAt = Date.now() + timer.remainingMs;
        timer.running = true;
        timer.finished = false;
        startTimerTick();
      }
      updateTimerDisplay();
      renderTimerPanel();
    };

    document.getElementById("tm-reset").onclick = (e) => {
      e.stopPropagation();
      timer.running = false;
      timer.finished = false;
      if (timer.intervalId) { clearInterval(timer.intervalId); timer.intervalId = null; }
      syncTimerActiveToBackend();
      timer.remainingMs = timer.totalMs;
      updateTimerDisplay();
      renderTimerPanel();
    };
  }

  function shelfCategoryIcon(cat) {
    if (cat === "video") return Icons.video;
    if (cat === "image") return Icons.image;
    if (cat === "audio") return Icons.music;
    if (cat === "folder") return Icons.folder;
    return Icons.file;
  }

  function renderShelf() {
    if (!shelfItems || shelfItems.length === 0) {
      shelfContent.innerHTML = `
        <div class="shelf-empty">
          <div class="shelf-empty-icon">${Icons.folder}</div>
          <span>${t("shelfEmpty")}</span>
        </div>
      `;
      return;
    }

    shelfContent.innerHTML = shelfItems.map((item, idx) => `
      <div class="shelf-tile" data-shelf-idx="${idx}" title="${esc(item.name)} — ${t("shelfDragHint")}">
        <div class="shelf-thumb cat-${esc(item.category)}">
          ${item.thumbnail
            ? `<img src="${esc(window.resolveMediaSrc(item.thumbnail))}" alt="" decoding="async" draggable="false" />`
            : shelfCategoryIcon(item.category)}
          <span class="shelf-ext">${esc(item.ext)}</span>
          <div class="shelf-actions">
            <button class="shelf-mini-btn" data-shelf-copy="${idx}" title="Copy">${Icons.copy}</button>
            <button class="shelf-mini-btn danger" data-shelf-del="${idx}" title="Remove">${Icons.close}</button>
          </div>
        </div>
        <span class="shelf-name">${esc(item.name)}</span>
      </div>
    `).join("");

    // Bind press-hold / drag-out -> native Windows OLE file drag!
    shelfContent.querySelectorAll(".shelf-tile").forEach((tile) => {
      const idx = Number(tile.dataset.shelfIdx);
      const item = shelfItems[idx];
      if (!item) return;

      let startX = 0, startY = 0, dragStarted = false, holdTimer = null;
      const beginNativeDrag = () => {
        if (dragStarted) return;
        dragStarted = true;
        if (holdTimer) { clearTimeout(holdTimer); holdTimer = null; }
        invoke("start_shelf_drag", { path: item.path });
      };

      const onMove = (ev) => {
        if (dragStarted) return;
        if (Math.hypot(ev.clientX - startX, ev.clientY - startY) > 6) {
          cleanup();
          beginNativeDrag();
        }
      };

      const onUp = () => {
        cleanup();
        if (!dragStarted) {
          // Quick click opens the file in its default Windows app
          invoke("open_url_or_app", { target: item.path, args: "", workingDir: "" });
        }
      };

      const cleanup = () => {
        if (holdTimer) { clearTimeout(holdTimer); holdTimer = null; }
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
      };

      tile.addEventListener("pointerdown", (ev) => {
        if (ev.button !== 0 || ev.target.closest(".shelf-mini-btn")) return;
        ev.stopPropagation();
        startX = ev.clientX;
        startY = ev.clientY;
        dragStarted = false;
        // On Linux/Wayland, initiating drag from a timer outside the live pointer event is rejected;
        // trigger strictly from `pointermove` inside the active gesture.
        if (meta.platform !== "linux") {
          holdTimer = setTimeout(() => {
            cleanup();
            beginNativeDrag();
          }, 210);
        }
        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", onUp);
      });

      tile.addEventListener("contextmenu", (ev) => {
        ev.preventDefault();
        ev.stopPropagation();
        invoke("remove_shelf_item", { path: item.path });
      });
    });

    shelfContent.querySelectorAll("[data-shelf-copy]").forEach((btn) => {
      btn.onclick = (e) => {
        e.stopPropagation();
        const item = shelfItems[Number(btn.dataset.shelfCopy)];
        if (item) invoke("copy_shelf_file", { path: item.path });
      };
    });
    shelfContent.querySelectorAll("[data-shelf-del]").forEach((btn) => {
      btn.onclick = (e) => {
        e.stopPropagation();
        const item = shelfItems[Number(btn.dataset.shelfDel)];
        if (item) invoke("remove_shelf_item", { path: item.path });
      };
    });
  }

  function showToast(html) {
    capToast.innerHTML = html;
    document.body.classList.add("has-toast");
    if (toastTimeout) clearTimeout(toastTimeout);
    toastTimeout = setTimeout(() => {
      document.body.classList.remove("has-toast");
    }, 3400);
  }

  function renderToolsPanel() {
    toolsContent.innerHTML = `
      <button class="tool-tile" id="tool-shot">
        <div class="tool-icon blue">${Icons.camera}</div>
        <span class="tool-name">${t("toolShot")}</span>
      </button>
      <button class="tool-tile" id="tool-picker">
        <div class="tool-icon purple" ${lastColor ? `style="background:${esc(lastColor)};"` : ""}>${Icons.dropper}</div>
        <span class="tool-name">${t("toolPicker")}</span>
      </button>
      <button class="tool-tile" id="tool-ocr">
        <div class="tool-icon green">${Icons.scanText}</div>
        <span class="tool-name">${t("toolOcr")}</span>
      </button>
    `;

    document.getElementById("tool-shot").onclick = (e) => {
      e.stopPropagation();
      invoke("take_screenshot");
    };
    document.getElementById("tool-picker").onclick = (e) => {
      e.stopPropagation();
      invoke("start_color_picker");
    };
    document.getElementById("tool-ocr").onclick = async (e) => {
      e.stopPropagation();
      await invoke("run_ocr_picker");
    };
  }

  let lastMediaKey = "";
  let lastCapArtKey = "";
  let lastMediaOn = null;

  function applyWaveLevels(levels) {
    lastAudioLevels = Array.isArray(levels) && levels.length >= 4 ? levels : null;
    const targets = [capWaves, npContent.querySelector(".wave-bars")];
    for (const el of targets) {
      if (!el) continue;
      const bars = el.querySelectorAll("span");
      if (!lastAudioLevels || !media.playing) {
        el.classList.remove("live");
        for (const b of bars) {
          b.style.transform = "";
          b.style.opacity = "";
        }
        continue;
      }
      el.classList.add("live");
      for (let i = 0; i < bars.length; i++) {
        const lvl = Math.max(0, Math.min(1, Number(lastAudioLevels[i] ?? 0)));
        bars[i].style.transform = `scaleY(${(0.18 + lvl * 0.82).toFixed(3)})`;
        bars[i].style.opacity = (0.48 + lvl * 0.52).toFixed(3);
      }
    }
  }

  function renderMedia() {
    const mediaOn = hasMedia();
    const mediaIdentityKey = mediaOn
      ? `${media.title || ""}|${media.artist || ""}|${media.app || ""}|${media.duration_ms || 0}`
      : "";
    triggerMediaBannerIfNew(mediaIdentityKey);
    updateBodyActivityClasses();

    const mediaStateChanged = lastMediaOn !== mediaOn;
    lastMediaOn = mediaOn;
    const trackKey = mediaOn
      ? `${mediaIdentityKey}|${media.thumbnail ? media.thumbnail.length : 0}`
      : "";

    // In Peek, only keep the tiny live-dot activity class updated; avoid building hidden <img>/DOM!
    if (stage === "peek") {
      if (mediaStateChanged) syncTab();
      return;
    }

    // Capsule mini view (only rebuild cover art <img> when track actually changes!)
    if (mediaOn) {
      if (trackKey !== lastCapArtKey) {
        lastCapArtKey = trackKey;
        capArt.innerHTML = media.thumbnail ? `<img src="${media.thumbnail}" alt="" />` : Icons.music;
      }
      capTrack.textContent = media.title || media.app || "Media";
      capWaves.classList.toggle("playing", !!media.playing);
      if (!media.playing) applyWaveLevels(null);
      else if (lastAudioLevels) applyWaveLevels(lastAudioLevels);
    } else if (lastCapArtKey !== "") {
      lastCapArtKey = "";
      applyWaveLevels(null);
    }

    // Expanded Now Playing card
    if (!mediaOn) {
      if (lastMediaKey !== "__empty__") {
        lastMediaKey = "__empty__";
        npContent.innerHTML = `
          <div class="np-empty">
            <div class="np-empty-icon">${Icons.music}</div>
            <span>${t("noMedia")}</span>
          </div>
        `;
      }
      if (mediaStateChanged) syncTab();
      return;
    }

    const dur = media.duration_ms || 0;
    const pos = Math.min(media.position_ms || 0, dur || media.position_ms || 0);
    const pct = dur > 0 ? Math.min(100, (pos / dur) * 100) : 0;

    if (!seeking) {
      // Fast in-place update when only position / play state changed (zero base64 image decode churn!)
      if (trackKey === lastMediaKey && npContent.querySelector(".np-seek-fill")) {
        const npArt = npContent.querySelector(".np-art");
        const waves = npContent.querySelector(".wave-bars");
        const toggleBtn = document.getElementById("np-toggle");
        const fill = npContent.querySelector(".np-seek-fill");
        const seekEl = npContent.querySelector(".np-seek");
        const timeStart = npContent.querySelector(".np-time");
        if (npArt) npArt.classList.toggle("playing", !!media.playing);
        if (waves) waves.classList.toggle("playing", !!media.playing);
        if (media.playing && lastAudioLevels) applyWaveLevels(lastAudioLevels);
        else if (!media.playing) applyWaveLevels(null);
        if (toggleBtn) toggleBtn.innerHTML = media.playing ? Icons.pause : Icons.play;
        if (fill) fill.style.width = `${pct}%`;
        if (seekEl && dur > 0) seekEl.value = pos;
        if (timeStart) timeStart.textContent = fmtTime(pos);
      } else {
        lastMediaKey = trackKey;
        npContent.innerHTML = `
          <div class="np-art ${media.playing ? "playing" : ""}">
            ${media.thumbnail ? `<img src="${media.thumbnail}" alt="" />` : Icons.music}
          </div>
          <div class="np-center">
            <div class="np-meta">
              <span class="np-title">${esc(media.title || media.app)}</span>
              <div class="np-sub-row">
                <span class="np-app-pill">${esc(media.app || "Media")}</span>
                ${media.artist ? `<span class="np-artist">${esc(media.artist)}</span>` : ""}
              </div>
            </div>
            <div class="np-progress-row">
              <span class="np-time">${fmtTime(pos)}</span>
              <div class="np-seek-wrap">
                <div class="np-seek-fill" style="width:${pct}%"></div>
                <input type="range" class="np-seek" min="0" max="${dur || 100}" value="${dur ? pos : 0}" ${dur ? "" : "disabled"} />
              </div>
              <span class="np-time">${dur ? fmtTime(dur) : "Live"}</span>
            </div>
          </div>
          <div class="np-right">
            <div class="wave-bars lg ${media.playing ? "playing" : ""}">
              <span></span><span></span><span></span><span></span>
            </div>
            <div class="np-controls">
              <button class="np-btn" id="np-prev" title="Previous">${Icons.prev}</button>
              <button class="np-btn primary" id="np-toggle" title="Play/Pause">${media.playing ? Icons.pause : Icons.play}</button>
              <button class="np-btn" id="np-next" title="Next">${Icons.next}</button>
            </div>
          </div>
        `;

        document.getElementById("np-prev").onclick = (e) => {
          e.stopPropagation();
          invoke("media_control", { action: "prev" });
        };
        document.getElementById("np-toggle").onclick = (e) => {
          e.stopPropagation();
          invoke("media_control", { action: "toggle" });
        };
        document.getElementById("np-next").onclick = (e) => {
          e.stopPropagation();
          invoke("media_control", { action: "next" });
        };
        if (media.playing && lastAudioLevels) applyWaveLevels(lastAudioLevels);

        const seekEl = npContent.querySelector(".np-seek");
        if (seekEl && dur > 0) {
          const fill = npContent.querySelector(".np-seek-fill");
          const timeStart = npContent.querySelector(".np-time");
          seekEl.onmousedown = () => { seeking = true; };
          seekEl.oninput = () => {
            const val = Number(seekEl.value);
            if (fill) fill.style.width = `${(val / dur) * 100}%`;
            if (timeStart) timeStart.textContent = fmtTime(val);
          };
          seekEl.onchange = () => {
            const val = Number(seekEl.value);
            seeking = false;
            invoke("media_control", { action: "seek", positionMs: Math.round(val) });
          };
        }
      }
    }

    if (mediaStateChanged) syncTab();
  }

  function inferNameFromPathOrUrl(val, kind) {
    if (!val) return "";
    if (kind === "url") {
      try {
        const host = new URL(normalizeUrl(val)).hostname.replace(/^www\./, "");
        const stem = host.split(".")[0] || host;
        return stem.charAt(0).toUpperCase() + stem.slice(1);
      } catch {
        return "";
      }
    }
    const base = val.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || val;
    return kind === "app" ? base.replace(/\.[^.]+$/, "") : base;
  }

  function renderSites() {
    if (!config) return;
    const links = config.quick_links || [];

    // Capsule mini preview: minimal "+" icon when empty, overlapping badges when populated
    if (links.length === 0) {
      dots.innerHTML = `<span class="cap-plus-dot">${Icons.plus}</span>`;
    } else {
      dots.innerHTML = links.slice(0, 4).map((l) => window.renderSiteBadge(l)).join("");
    }

    // Expanded Shortcuts strip: when empty, show ONLY the clean "+" button (no forced defaults!)
    if (links.length === 0) {
      strip.innerHTML = `
        <div class="empty-plus-wrap">
          <button class="add-hero-btn" id="hero-add-btn" title="${t("addSite")}">
            ${Icons.plus}
          </button>
        </div>
      `;
      document.getElementById("hero-add-btn").onclick = (e) => {
        e.stopPropagation();
        invoke("set_stage", { stage: "settings" });
      };
      return;
    }

    strip.innerHTML = links.map((l, idx) => {
      const target = l.target || l.url || "";
      return `
        <button class="site-tile" style="--i:${idx}" data-target="${esc(target)}" data-idx="${idx}" title="${esc(target)}">
          ${window.renderSiteBadge(l)}
          <span class="site-name">${esc(l.name)}</span>
        </button>
      `;
    }).join("");

    strip.querySelectorAll("[data-target]").forEach((el) => {
      el.onclick = (e) => {
        e.stopPropagation();
        const item = links[Number(el.dataset.idx)];
        invoke("open_url_or_app", {
          target: item?.target || el.dataset.target,
          args: item?.args || "",
          workingDir: item?.working_dir || "",
        });
      };
      el.oncontextmenu = (e) => {
        e.preventDefault();
        e.stopPropagation();
        const idx = Number(el.dataset.idx);
        savePatch({ quick_links: links.filter((_, i) => i !== idx) });
      };
    });
  }

  const DEFAULT_SETTINGS = {
    language: "en",
    theme: "dark",
    match_taskbar_color: false,
    hover_glow: false,
    capsule_width: 210,
    capsule_height: 34,
    peek_visible_ratio: 0.34,
    capsule_stay_secs: 30,
    top_offset: 6,
    expanded_width: 580,
    expanded_height: 142,
    opacity: 0.90,
    show_media: true,
    auto_hide_fullscreen: true,
    monitor_index: 0,
  };

  function discardSettingsDraft() {
    settingsDraft = null;
    autostartDraft = !!autostart;
    invoke("set_pinned", { pinned: false });
  }

  function patchDraft(patch) {
    if (!settingsDraft) settingsDraft = JSON.parse(JSON.stringify(config));
    settingsDraft = { ...settingsDraft, ...patch };
    invoke("set_pinned", { pinned: false });
    renderSettings();
  }

  async function commitSettingsDraft() {
    if (settingsDraft) {
      config = await invoke("save_config", { config: settingsDraft });
      settingsDraft = null;
    }
    if (autostartDraft !== !!autostart) {
      autostart = await invoke("set_autostart_enabled", { enabled: autostartDraft });
    }
    invoke("set_pinned", { pinned: false });
    applyThemeAndStage();
    renderSites();
    renderMedia();
    invoke("set_stage", { stage: "capsule" });
  }

  function renderSettings() {
    if (!config) return;
    const s = settingsDraft || config;
    const autoVal = settingsDraft ? autostartDraft : autostart;
    const monitors = meta.monitors || [];

    settingsView.innerHTML = `
      <div class="hub-header">
        <div class="row-inline">
          <button class="icon-btn" id="st-back" title="${t("back")}">${Icons.back}</button>
          <span class="hub-title">${t("settingsTitle")}</span>
        </div>
        <div class="row-inline">
          <button class="btn" id="st-reset" title="${t("resetTitle")}">${t("reset")}</button>
          <button class="btn primary" id="st-done">${t("done")}</button>
        </div>
      </div>

      <div class="card">
        <div class="setting-row">
          <span class="setting-title">${t("language")}</span>
          <select class="select-input" id="st-lang">
            <option value="en" ${s.language === "en" ? "selected" : ""}>English</option>
            <option value="fr" ${s.language === "fr" ? "selected" : ""}>Français</option>
            <option value="ar" ${s.language === "ar" ? "selected" : ""}>العربية</option>
          </select>
        </div>
        <div class="setting-row">
          <span class="setting-title">${(meta.platform === "linux" || meta.platform === "macos") ? t("matchSystemTheme") : t("matchTaskbar")}</span>
          <label class="switch">
            <input type="checkbox" id="st-tb-color" ${s.match_taskbar_color ? "checked" : ""} />
            <span class="switch-track"></span>
          </label>
        </div>
        <div class="setting-row">
          <span class="setting-title">${t("hoverGlow")}</span>
          <label class="switch">
            <input type="checkbox" id="st-hover-glow" ${s.hover_glow ? "checked" : ""} />
            <span class="switch-track"></span>
          </label>
        </div>
        <div class="setting-row">
          <span class="setting-title">${t("theme")}</span>
          <select class="select-input" id="st-theme">
            <option value="dark" ${s.theme === "dark" ? "selected" : ""}>${t("dark")}</option>
            <option value="light" ${s.theme === "light" ? "selected" : ""}>${t("light")}</option>
          </select>
        </div>
        <div class="setting-row">
          <span class="setting-title">${t("monitor")}</span>
          <select class="select-input" id="st-mon">
            ${(monitors.length ? monitors : [{ index: 0, width: 1920, height: 1080, is_primary: true }]).map((m) => `
              <option value="${m.index}" ${s.monitor_index === m.index ? "selected" : ""}>
                #${m.index + 1} (${m.width}×${m.height})${m.is_primary ? " · " + t("primary") : ""}
              </option>
            `).join("")}
          </select>
        </div>
        <div class="slider-row">
          <span class="setting-title" style="min-width:116px;">${t("staySecs")}</span>
          <input type="range" min="5" max="120" value="${s.capsule_stay_secs}" id="st-stay" />
          <span class="slider-val" id="st-stay-val">${s.capsule_stay_secs}${t("secSuffix")}</span>
        </div>
        <div class="slider-row">
          <span class="setting-title" style="min-width:116px;">${t("expandedWidth")}</span>
          <input type="range" min="420" max="900" value="${s.expanded_width}" id="st-ew" />
          <span class="slider-val" id="st-ew-val">${s.expanded_width}px</span>
        </div>
        <div class="slider-row">
          <span class="setting-title" style="min-width:116px;">${t("expandedHeight")}</span>
          <input type="range" min="112" max="200" value="${s.expanded_height}" id="st-eh" />
          <span class="slider-val" id="st-eh-val">${s.expanded_height}px</span>
        </div>
        <div class="slider-row">
          <span class="setting-title" style="min-width:116px;">${t("opacity")}</span>
          <input type="range" min="55" max="98" value="${Math.round(s.opacity * 100)}" id="st-op" />
          <span class="slider-val" id="st-op-val">${Math.round(s.opacity * 100)}%</span>
        </div>
        <div class="setting-row">
          <span class="setting-title">${t("showMedia")}</span>
          <label class="switch">
            <input type="checkbox" id="st-media" ${s.show_media !== false ? "checked" : ""} />
            <span class="switch-track"></span>
          </label>
        </div>
        <div class="setting-row">
          <span class="setting-title">${t("autoHideFs")}</span>
          <label class="switch">
            <input type="checkbox" id="st-fs" ${s.auto_hide_fullscreen ? "checked" : ""} />
            <span class="switch-track"></span>
          </label>
        </div>
        <div class="setting-row">
          <span class="setting-title">${(meta.platform === "linux" || meta.platform === "macos") ? t("autostartLogin") : t("autostart")}</span>
          <label class="switch">
            <input type="checkbox" id="st-autostart" ${autoVal ? "checked" : ""} />
            <span class="switch-track"></span>
          </label>
        </div>
      </div>
      <div class="card update-card">
        <div class="setting-row">
          <div class="update-info">
            <span class="setting-title">${t("updatesTitle")}</span>
            <span class="update-status" id="st-update-status">v${esc(meta.version || "0.0.4-beta")}</span>
          </div>
          <div class="update-actions">
            <button class="btn primary update-pill" id="st-download-update" style="display:none;">${t("downloadUpdate")}</button>
            <button class="btn update-pill" id="st-check-update">${t("checkUpdate")}</button>
          </div>
        </div>
      </div>
    `;

    const applyUpdateUi = () => {
      const statusEl = document.getElementById("st-update-status");
      const checkBtn = document.getElementById("st-check-update");
      const dlBtn = document.getElementById("st-download-update");
      if (!statusEl || !checkBtn || !dlBtn) return;

      const curVer = `v${meta.version || "0.0.4-beta"}`;
      statusEl.classList.remove("ok", "avail", "err");
      dlBtn.style.display = "none";
      dlBtn.disabled = false;
      checkBtn.disabled = !!updateState.checking || !!updateState.installing;
      checkBtn.textContent = updateState.checking ? t("checkingUpdate") : t("checkUpdate");

      if (updateState.installing) {
        statusEl.classList.add("avail");
        statusEl.textContent = t("installingUpdate");
        dlBtn.style.display = "inline-flex";
        dlBtn.disabled = true;
        dlBtn.textContent = t("installingUpdate");
        return;
      }

      if (updateState.checking) {
        statusEl.textContent = `${curVer} · ${t("checkingUpdate")}`;
        return;
      }

      const r = updateState.result;
      if (!r) {
        statusEl.textContent = curVer;
        return;
      }
      if (r.status === "update_available") {
        if (updateState.installError) {
          statusEl.classList.add("err");
          statusEl.textContent = `${t("updateInstallFailed")} · ${curVer}`;
          dlBtn.style.display = "inline-flex";
          dlBtn.textContent = t("downloadUpdate");
          dlBtn.onclick = (e) => {
            e.stopPropagation();
            invoke("open_url_or_app", { target: r.download_url || r.release_url });
          };
          return;
        }
        statusEl.classList.add("avail");
        statusEl.textContent = `${t("updateAvailable")} v${r.latest_version}`;
        dlBtn.style.display = "inline-flex";
        if (r.can_auto_update) {
          dlBtn.textContent = t("installUpdate");
          dlBtn.onclick = async (e) => {
            e.stopPropagation();
            if (updateState.installing) return;
            updateState.installing = true;
            updateState.installError = "";
            applyUpdateUi();
            try {
              await invoke("install_update");
            } catch (err) {
              updateState.installing = false;
              updateState.installError = String(err || "error");
              applyUpdateUi();
            }
          };
        } else {
          dlBtn.textContent = t("downloadUpdate");
          dlBtn.onclick = (e) => {
            e.stopPropagation();
            invoke("open_url_or_app", { target: r.download_url || r.release_url });
          };
        }
      } else if (r.status === "up_to_date") {
        statusEl.classList.add("ok");
        statusEl.textContent = `${t("upToDate")} (${curVer})`;
      } else if (r.status === "no_releases") {
        statusEl.textContent = `${curVer} · ${t("noReleasesYet")}`;
      } else {
        statusEl.classList.add("err");
        statusEl.textContent = `${curVer} · ${t("updateCheckFailed")}`;
      }
    };

    applyUpdateUi();

    document.getElementById("st-check-update").onclick = async (e) => {
      e.stopPropagation();
      if (updateState.checking || updateState.installing) return;
      updateState.checking = true;
      updateState.installError = "";
      updateState.result = null;
      applyUpdateUi();
      try {
        updateState.result = await invoke("check_update");
      } catch {
        updateState.result = { status: "error" };
      } finally {
        updateState.checking = false;
        applyUpdateUi();
      }
    };

    document.getElementById("st-back").onclick = () => {
      discardSettingsDraft();
      invoke("set_stage", { stage: "expanded" });
    };
    document.getElementById("st-reset").onclick = () => {
      autostartDraft = true;
      patchDraft(DEFAULT_SETTINGS);
    };
    document.getElementById("st-done").onclick = () => commitSettingsDraft();
    document.getElementById("st-lang").onchange = (e) => patchDraft({ language: e.target.value });
    document.getElementById("st-tb-color").onchange = (e) => patchDraft({ match_taskbar_color: e.target.checked });
    document.getElementById("st-hover-glow").onchange = (e) => patchDraft({ hover_glow: e.target.checked });
    document.getElementById("st-theme").onchange = (e) => patchDraft({ theme: e.target.value, match_taskbar_color: false });
    document.getElementById("st-mon").onchange = (e) => patchDraft({ monitor_index: Number(e.target.value) });
    document.getElementById("st-media").onchange = (e) => patchDraft({ show_media: e.target.checked });
    document.getElementById("st-fs").onchange = (e) => patchDraft({ auto_hide_fullscreen: e.target.checked });
    document.getElementById("st-autostart").onchange = (e) => {
      autostartDraft = !!e.target.checked;
    };

    // Pin while native <select> popup is open so selecting an item never triggers outside-click dismiss
    settingsView.querySelectorAll("select").forEach((sel) => {
      sel.onmousedown = () => invoke("set_pinned", { pinned: true });
      sel.onfocus = () => invoke("set_pinned", { pinned: true });
      sel.onblur = () => invoke("set_pinned", { pinned: false });
    });

    const bindRange = (id, key, suffix, scale = 1) => {
      const el = document.getElementById(id);
      const valEl = document.getElementById(id + "-val");
      el.oninput = () => { valEl.textContent = el.value + suffix; };
      el.onchange = () => patchDraft({ [key]: Number(el.value) / scale });
    };
    bindRange("st-stay", "capsule_stay_secs", t("secSuffix"), 1);
    bindRange("st-ew", "expanded_width", "px", 1);
    bindRange("st-eh", "expanded_height", "px", 1);
    bindRange("st-op", "opacity", "%", 100);
  }

  async function savePatch(patch) {
    config = await invoke("save_config", { config: { ...config, ...patch } });
    applyThemeAndStage();
    renderSites();
    renderMedia();
    if (stage === "settings") renderSettings();
  }

  // Tab switchers
  tabMediaBtn.onclick = (e) => {
    e.stopPropagation();
    userPickedTab = true;
    activeTab = "media";
    syncTab();
    renderMedia();
  };
  tabSitesBtn.onclick = (e) => {
    e.stopPropagation();
    userPickedTab = true;
    activeTab = "sites";
    syncTab();
  };
  tabShelfBtn.onclick = (e) => {
    e.stopPropagation();
    userPickedTab = true;
    activeTab = "shelf";
    syncTab();
    renderShelf();
  };
  tabTimerBtn.onclick = (e) => {
    e.stopPropagation();
    userPickedTab = true;
    activeTab = "timer";
    syncTab();
    renderTimerPanel();
    updateTimerDisplay(true);
  };
  tabToolsBtn.onclick = (e) => {
    e.stopPropagation();
    userPickedTab = true;
    activeTab = "tools";
    syncTab();
    renderToolsPanel();
  };

  // Liquid glass specular sheen tracks pointer (rAF-throttled)
  let sheenRaf = 0;
  let pendingMx = 50;
  let pendingMy = 20;
  shell.addEventListener("pointermove", (e) => {
    if (!config || !config.hover_glow) return;
    const r = shell.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) {
      pendingMx = ((e.clientX - r.left) / r.width) * 100;
      pendingMy = ((e.clientY - r.top) / r.height) * 100;
      if (!sheenRaf) {
        sheenRaf = requestAnimationFrame(() => {
          sheenRaf = 0;
          shell.style.setProperty("--mx", `${pendingMx}%`);
          shell.style.setProperty("--my", `${pendingMy}%`);
        });
      }
    }
  });

  shell.addEventListener("mouseenter", () => invoke("morph_enter"));
  shell.addEventListener("click", () => {
    if (stage === "peek" || stage === "capsule") {
      invoke("morph_click");
    }
  });

  urlInput.addEventListener("focus", () => invoke("set_pinned", { pinned: true }));
  urlInput.addEventListener("blur", () => {
    if (stage !== "settings") invoke("set_pinned", { pinned: false });
  });

  urlForm.onsubmit = (e) => {
    e.preventDefault();
    const target = normalizeUrl(urlInput.value);
    if (target) {
      urlInput.value = "";
      invoke("open_url_or_app", { target });
    }
  };

  btnSettings.onclick = (e) => {
    e.stopPropagation();
    invoke("set_stage", { stage: "settings" });
  };
  btnAdd.onclick = (e) => {
    e.stopPropagation();
    invoke("set_stage", { stage: "settings" });
  };
  btnQuit.onclick = (e) => {
    e.stopPropagation();
    invoke("quit_app");
  };

  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      if (stage === "settings") {
        discardSettingsDraft();
        invoke("set_stage", { stage: "expanded" });
      }
      else if (stage === "expanded") invoke("set_stage", { stage: "capsule" });
      else if (stage === "capsule") invoke("set_stage", { stage: "peek" });
    }
  });

  listen("stage:changed", (ev) => {
    const p = ev.payload;
    const prev = stage;
    stage = p.stage || "peek";
    const configUpdated = !!p.config;
    if (p.config) config = p.config;
    if (p.media) media = p.media;
    if (p.meta) meta = p.meta;
    applyThemeAndStage(prev);
    if (stage === "peek") {
      schedulePeekUnload();
    } else {
      cancelPeekUnload();
      if (configUpdated || prev === "peek") renderSites();
      if (p.media || stage === "capsule" || stage === "expanded") renderMedia();
      if (stage === "expanded") {
        if (!shelfContent.children.length) renderShelf();
        if (!tmContent.children.length) renderTimerPanel();
        if (!toolsContent.children.length) renderToolsPanel();
      }
      if (stage === "capsule" || stage === "expanded") updateTimerDisplay(true);
      if (stage === "settings" && prev !== "settings") {
        settingsDraft = JSON.parse(JSON.stringify(config));
        autostartDraft = !!autostart;
        invoke("set_pinned", { pinned: false });
        renderSettings();
      } else if (stage === "settings") {
        renderSettings();
      } else if (prev === "settings" && settingsDraft) {
        discardSettingsDraft();
        applyThemeAndStage();
        renderSites();
        renderMedia();
      }
    }
  });

  listen("media:updated", (ev) => {
    const incoming = ev.payload;
    if (incoming) {
      // Preserve existing thumbnail when Rust omits unchanged cover art on position ticks
      const prevThumb = media?.thumbnail || null;
      const sameTrack = media
        && media.active === incoming.active
        && media.title === incoming.title
        && media.artist === incoming.artist
        && media.app === incoming.app
        && media.duration_ms === incoming.duration_ms;
      media = (incoming.thumbnail === null && sameTrack)
        ? { ...incoming, thumbnail: prevThumb }
        : incoming;
    }
    renderMedia();
  });

  listen("audio:levels", (ev) => {
    applyWaveLevels(ev.payload);
  });

  listen("drag:state", (ev) => {
    const active = !!ev.payload;
    document.body.classList.toggle("is-dragging", active);
  });

  listen("taskbar:color", (ev) => {
    if (ev.payload) {
      taskbarColor = ev.payload;
      applyThemeAndStage();
    }
  });

  listen("shelf:updated", (ev) => {
    shelfItems = ev.payload || [];
    const sc = shelfItems.length;
    tabShelfBtn.innerHTML = `${Icons.folder}<span>${t("tabShelf")}</span>${sc > 0 ? `<b class="tab-count">${sc}</b>` : ""}`;
    renderShelf();
    requestAnimationFrame(() => updateSegPill(false));
  });

  // Bonus HTML5 drag fallback for dragging URLs from browser OR `file://` URIs on Linux/Wayland
  shell.addEventListener("dragover", (e) => {
    e.preventDefault();
  });
  shell.addEventListener("drop", (e) => {
    const raw = e.dataTransfer?.getData("text/uri-list") || e.dataTransfer?.getData("text/plain") || "";
    const lines = raw
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter((l) => l && !l.startsWith("#"));
    if (!lines.length) return;

    const filePaths = [];
    for (const line of lines) {
      if (/^file:\/\//i.test(line)) {
        try {
          const u = new URL(line);
          filePaths.push(decodeURIComponent(u.pathname));
        } catch {
          const fallback = line.replace(/^file:\/\/(?:localhost)?/i, "");
          try {
            filePaths.push(decodeURIComponent(fallback));
          } catch {
            filePaths.push(fallback);
          }
        }
      }
    }
    if (filePaths.length > 0) {
      e.preventDefault();
      document.body.classList.remove("is-dragging");
      invoke("drop_local_paths", { paths: filePaths });
      return;
    }

    const trimmed = lines[0];
    e.preventDefault();
    document.body.classList.remove("is-dragging");
    if (/^https?:\/\//i.test(trimmed) || (trimmed.includes(".") && !trimmed.includes(" "))) {
      const target = normalizeUrl(trimmed);
      const links = config?.quick_links || [];
      if (links.some((l) => (l.target || l.url || "").toLowerCase() === target.toLowerCase())) {
        showToast(`<span class="toast-dot err"></span><span class="toast-sub">${t("existsToast")}</span>`);
        return;
      }
      const name = inferNameFromPathOrUrl(target, "url") || target;
      const icon = window.detectBrandKey(target, "");
      userPickedTab = true;
      activeTab = "sites";
      savePatch({ quick_links: [...links, { name, target, kind: "url", icon, color: "" }] });
      showToast(`<span class="toast-dot ok"></span><span class="toast-sub">${t("addedToast")} ${esc(name)}</span>`);
    }
  });

  listen("tool:toast", (ev) => {
    const p = ev.payload || {};
    if (p.kind === "color" && p.value) {
      lastColor = p.value;
      renderToolsPanel();
      showToast(`<span class="toast-swatch" style="background:${esc(p.value)};"></span><span class="toast-hex">${esc(p.value)}</span><span class="toast-sub">${t("copied")}</span>`);
    } else if (p.kind === "ocr") {
      const msg = (p.ok && (!p.value || p.value === "Copied")) ? t("copied") : esc(p.value || "OCR");
      showToast(`<span class="toast-dot ${p.ok ? "ok" : "err"}"></span><span class="toast-hex">OCR</span><span class="toast-sub">${msg}</span>`);
    } else if (p.kind === "added") {
      userPickedTab = true;
      activeTab = "sites";
      syncTab();
      showToast(`<span class="toast-dot ok"></span><span class="toast-sub">${t("addedToast")} ${esc(p.value || "")}</span>`);
    } else if (p.kind === "shelf_added") {
      userPickedTab = true;
      activeTab = "shelf";
      syncTab();
      showToast(`<span class="toast-dot ok"></span><span class="toast-sub">${t("shelfAdded")} ${esc(p.value || "")}</span>`);
    } else if (p.kind === "file_copied") {
      showToast(`<span class="toast-dot ok"></span><span class="toast-sub">${t("fileCopied")}</span>`);
    } else if (p.kind === "error") {
      showToast(`<span class="toast-dot err"></span><span class="toast-sub">${esc(p.value || "Error")}</span>`);
    } else if (p.kind === "exists") {
      showToast(`<span class="toast-dot err"></span><span class="toast-sub">${t("existsToast")}</span>`);
    }
  });

  listen("config:updated", (ev) => {
    config = ev.payload;
    applyThemeAndStage();
    renderSites();
    renderMedia();
    if (stage === "settings" && !settingsDraft) renderSettings();
  });

  Promise.all([
    invoke("get_config"),
    invoke("get_meta"),
    invoke("get_media"),
    invoke("get_shelf"),
    invoke("get_autostart"),
    invoke("read_taskbar_color"),
  ]).then(([cfg, m, med, shelf, auto, tb]) => {
    config = cfg;
    meta = m;
    if (med) media = med;
    autostart = !!auto;
    if (tb) taskbarColor = tb;
    shelfItems = shelf || [];
    applyThemeAndStage();
    if (stage === "peek") {
      schedulePeekUnload();
    } else {
      renderSites();
      renderShelf();
      renderMedia();
      renderTimerPanel();
      renderToolsPanel();
      updateTimerDisplay(true);
    }
  });
})();
