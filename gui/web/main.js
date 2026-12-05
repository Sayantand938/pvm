/* pvm desktop — unlock, browse, edit and generate. No framework, no bundler. */

const app = document.getElementById("app");
const toastRoot = document.getElementById("toasts");
const modalRoot = document.getElementById("modal-root");

const isMac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
const MOD = isMac ? "⌘" : "Ctrl";
const IDLE_MS = 5 * 60 * 1000;
const CLIPBOARD_SECONDS = 30;
const compactQuery = window.matchMedia("(max-width: 720px)");
const coarsePointer = window.matchMedia("(pointer: coarse)");
const MASK = "••••••••••••";

const ICONS = {
  lock: '<rect x="4" y="10" width="16" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>',
  search: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  eye: '<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/>',
  "eye-off":
    '<path d="m3 3 18 18"/><path d="M10.6 10.6a2 2 0 0 0 2.8 2.8"/><path d="M9.9 5.2A10.7 10.7 0 0 1 12 5c6.5 0 10 7 10 7a17.6 17.6 0 0 1-3.2 4.2"/><path d="M6.1 6.1A17.8 17.8 0 0 0 2 12s3.5 7 10 7a10.7 10.7 0 0 0 5.9-1.9"/>',
  copy: '<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1"/>',
  check: '<path d="m4 12 5 5L20 6"/>',
  edit: '<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L8 18l-4 1 1-4Z"/>',
  trash:
    '<path d="M4 7h16"/><path d="M9 7V5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2"/><path d="M6 7l1 13a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1l1-13"/><path d="M10 11v6M14 11v6"/>',
  settings:
    '<path d="M4 7h10M18 7h2M4 17h2M10 17h10"/><circle cx="16" cy="7" r="2"/><circle cx="8" cy="17" r="2"/>',
  "external-link":
    '<path d="M14 4h6v6"/><path d="M20 4 10 14"/><path d="M18 13v6a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h6"/>',
  x: '<path d="M6 6l12 12M18 6 6 18"/>',
  alert: '<path d="M12 3 2 21h20L12 3Z"/><path d="M12 9v5M12 18h.01"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
  globe:
    '<circle cx="12" cy="12" r="9"/><path d="M3 12h18"/><path d="M12 3a14 14 0 0 1 0 18a14 14 0 0 1 0-18"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  key: '<circle cx="8" cy="15" r="4"/><path d="m11 12 8-8M16 4l4 4M14 6l4 4"/>',
  refresh: '<path d="M20 11a8 8 0 1 0-2.3 6.3"/><path d="M20 4v7h-7"/>',
  note: '<path d="M5 3h9l5 5v13H5Z"/><path d="M14 3v5h5"/><path d="M8 13h7M8 17h5"/>',
  shield: '<path d="M12 3 4 6v6c0 5 3.5 8 8 9 4.5-1 8-4 8-9V6Z"/>',
  "arrow-right": '<path d="M4 12h16M14 6l6 6-6 6"/>',
  "arrow-left": '<path d="M20 12H4M10 6l-6 6 6 6"/>',
  "chevron-right": '<path d="m9 6 6 6-6 6"/>',
};

const state = {
  info: null,
  accounts: [],
  accountId: null,
  selectedAccount: null,
  profilesEnabled: false,
  entries: [],
  selected: null,
  entry: null,
  view: "locked",
  query: "",
  revealed: false,
  dirty: false,
  editorInitial: null,
  totpTimer: null,
  totpTick: null,
  idleTimer: null,
  modal: null,
  el: null,
  pane: "list",
  rows: new Map(),
  listSource: null,
  lastActivity: 0,
};

// ------------------------------------------------------------------ helpers

function h(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs || {})) {
    if (value === null || value === undefined || value === false) continue;
    if (key === "class") node.className = value;
    else if (key === "text") node.textContent = value;
    else if (key === "html") node.innerHTML = value;
    else if (key === "dataset") Object.assign(node.dataset, value);
    else if (key === "value") node.value = value;
    else if (key === "checked" || key === "disabled" || key === "selected") node[key] = Boolean(value);
    else if (key.startsWith("on") && typeof value === "function") {
      node.addEventListener(key.slice(2).toLowerCase(), value);
    } else node.setAttribute(key, value);
  }
  for (const child of children.flat(Infinity)) {
    if (child === null || child === undefined || child === false) continue;
    node.append(child.nodeType ? child : document.createTextNode(String(child)));
  }
  return node;
}

// Static SVG markup is parsed once per (name, size) and cloned afterwards.
const svgCache = new Map();

function cachedSvg(key, className, markup) {
  let template = svgCache.get(key);
  if (!template) {
    template = h("span", { class: className, "aria-hidden": "true" });
    template.innerHTML = markup;
    svgCache.set(key, template);
  }
  return template.cloneNode(true);
}

function icon(name, size = 16) {
  return cachedSvg(
    `icon:${name}:${size}`,
    "icon",
    `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">${ICONS[name] || ""}</svg>`,
  );
}

function seal(size = 40) {
  return cachedSvg(
    `seal:${size}`,
    "seal",
    `<svg width="${size}" height="${size}" viewBox="0 0 64 64" fill="none">
    <circle cx="32" cy="32" r="27" stroke="currentColor" stroke-width="2"/>
    <circle cx="32" cy="32" r="21" stroke="currentColor" stroke-width="0.6" opacity=".42"/>
    <circle cx="32" cy="29" r="6.4" fill="currentColor"/>
    <path d="M32 33.5 35 44a3.4 3.4 0 0 1-6 0z" fill="currentColor"/>
  </svg>`,
  );
}

function isCompact() {
  return compactQuery.matches;
}

function invoke(command, args = {}) {
  const bridge = window.__TAURI__ && window.__TAURI__.core;
  if (!bridge || typeof bridge.invoke !== "function") {
    return Promise.reject(new Error("The desktop bridge is not available."));
  }
  return bridge.invoke(command, args);
}

function appInfo(accountId = state.accountId) {
  return invoke("app_info", { accountId: accountId ?? null });
}

function humanError(error) {
  let text = error && typeof error === "object" ? error.message || String(error) : String(error);
  text = text.replace(/^pvm:\s*/, "");
  return text;
}

function setBusy(button, busy, label) {
  if (!button) return;
  if (busy) {
    button._restore = [...button.childNodes];
    button.disabled = true;
    button.classList.add("busy");
    button.replaceChildren(h("span", { class: "spinner" }), document.createTextNode(label || "Working…"));
  } else {
    button.disabled = false;
    button.classList.remove("busy");
    button.replaceChildren(...(button._restore || []));
  }
}

function showError(box, message) {
  if (!box) return;
  box.textContent = message;
  box.hidden = !message;
}

function toast(message, kind = "info") {
  if (!toastRoot) return;
  while (toastRoot.children.length >= 4) toastRoot.firstElementChild.remove();
  const node = h(
    "div",
    { class: `toast ${kind === "error" ? "error" : ""}` },
    icon(kind === "error" ? "alert" : "check", 15),
    h("span", {}, message),
  );
  toastRoot.append(node);
  setTimeout(() => {
    node.classList.add("out");
    setTimeout(() => node.remove(), 240);
  }, 4200);
}

function formatBytes(bytes) {
  if (bytes === null || bytes === undefined) return "—";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

const dateFmt = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short", year: "numeric" });
const dateTimeFmt = new Intl.DateTimeFormat(undefined, {
  day: "numeric",
  month: "short",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

function formatDate(seconds) {
  if (!seconds) return "—";
  const date = new Date(seconds * 1000);
  return Number.isNaN(date.getTime()) ? "—" : dateFmt.format(date);
}

function formatDateTime(seconds) {
  if (!seconds) return "—";
  const date = new Date(seconds * 1000);
  return Number.isNaN(date.getTime()) ? "—" : dateTimeFmt.format(date);
}

function prettyUrl(url) {
  if (!url) return "";
  try {
    const parsed = new URL(url);
    const path = parsed.pathname === "/" ? "" : parsed.pathname;
    return `${parsed.hostname}${path}`;
  } catch {
    return url;
  }
}

function monogram(name) {
  const first = [...name.trim()][0];
  return first ? first.toUpperCase() : "·";
}

function passwordScore(password) {
  const length = [...password].length;
  if (!length) return 0;
  if (length < 8) return 1;
  const classes = [/[a-z]/, /[A-Z]/, /\d/, /[^A-Za-z0-9]/].filter((re) => re.test(password)).length;
  let score = 1;
  if (length >= 12) score = 2;
  if (length >= 16) score = 3;
  if (length >= 20) score = 4;
  if (classes < 2 && score > 2) score = 2;
  return score;
}

function strengthMeter() {
  const segments = [h("i"), h("i"), h("i"), h("i")];
  const label = h("span", { class: "strength-label" }, "At least 8 characters");
  const node = h("div", {}, h("div", { class: "strength" }, ...segments), label);
  function update(password) {
    const score = passwordScore(password);
    segments.forEach((segment, index) => segment.classList.toggle("on", index < score));
    if (!password) label.textContent = "At least 8 characters";
    else if ([...password].length < 8) label.textContent = "Too short";
    else label.textContent = ["", "Weak", "Fair", "Good", "Strong"][score];
  }
  return { node, update };
}

function secureField({ label, name, autocomplete, placeholder, autofocus = false, hint = null }) {
  const input = h("input", {
    type: "password",
    name,
    autocomplete,
    placeholder,
    spellcheck: "false",
    "aria-label": label,
    "data-autofocus": autofocus || null,
  });
  const toggle = h(
    "button",
    {
      type: "button",
      class: "input-action",
      tabindex: "-1",
      "aria-label": "Show password",
      onclick: () => {
        const showing = input.type === "text";
        input.type = showing ? "password" : "text";
        toggle.replaceChildren(icon(showing ? "eye" : "eye-off", 16));
        toggle.setAttribute("aria-label", showing ? "Show password" : "Hide password");
        input.focus();
      },
    },
    icon("eye", 16),
  );
  return {
    field: h(
      "label",
      { class: "form-field" },
      h("span", {}, label),
      h("div", { class: "input-wrap" }, input, toggle),
      hint ? h("span", { class: "field-hint" }, hint) : null,
    ),
    input,
  };
}

// ------------------------------------------------------------------- modals

function openModal({ title, subtitle = null, body, actions = [], width = 520, onClose = null }) {
  const previous = document.activeElement;
  let closed = false;

  function close() {
    if (closed) return;
    closed = true;
    state.modal = null;
    modalRoot.replaceChildren();
    if (previous && document.contains(previous) && typeof previous.focus === "function") previous.focus();
    if (onClose) onClose();
  }

  const bodyNode = typeof body === "string" ? h("p", {}, body) : body;
  const panel = h(
    "div",
    {
      class: "modal",
      role: "dialog",
      "aria-modal": "true",
      "aria-label": title,
      style: `--modal-width:${width}px`,
    },
    h(
      "header",
      { class: "modal-head" },
      h(
        "div",
        {},
        h("h2", { class: "modal-title" }, title),
        subtitle ? h("p", { class: "modal-sub" }, subtitle) : null,
      ),
      h("button", { class: "icon-btn", type: "button", "aria-label": "Close", onclick: close }, icon("x", 18)),
    ),
    h("div", { class: "modal-body" }, bodyNode),
    actions.length ? h("footer", { class: "modal-actions" }, ...actions) : null,
  );

  panel.addEventListener("keydown", (event) => {
    if (event.key !== "Tab") return;
    const items = [...panel.querySelectorAll("button, input, textarea, a[href], select")].filter(
      (element) => !element.disabled && element.offsetParent !== null,
    );
    if (!items.length) return;
    const first = items[0];
    const last = items[items.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  });

  const backdrop = h(
    "div",
    {
      class: "backdrop",
      onclick: (event) => {
        if (event.target === backdrop) close();
      },
    },
    panel,
  );

  state.modal = { close };
  modalRoot.replaceChildren(backdrop);
  requestAnimationFrame(() => {
    const target = panel.querySelector("[data-autofocus]") || panel.querySelector("input, textarea, button");
    if (target) target.focus();
  });

  return { close, panel };
}

function confirmDialog({ title, body, confirmLabel = "Confirm", danger = false }) {
  return new Promise((resolve) => {
    let settled = false;
    let closeModal = () => {};
    const finish = (value) => {
      if (settled) return;
      settled = true;
      closeModal();
      resolve(value);
    };
    const cancel = h(
      "button",
      { class: "btn ghost", type: "button", "data-autofocus": true, onclick: () => finish(false) },
      "Cancel",
    );
    const confirm = h(
      "button",
      {
        class: `btn ${danger ? "danger-solid" : "primary"}`,
        type: "button",
        onclick: () => finish(true),
      },
      confirmLabel,
    );
    const modal = openModal({
      title,
      body,
      actions: [cancel, confirm],
      onClose: () => finish(false),
    });
    closeModal = modal.close;
  });
}

// ------------------------------------------------------------------- unlock

function renderFatal(error) {
  app.replaceChildren(
    h(
      "div",
      { class: "fatal" },
      seal(64),
      h("h1", {}, "pvm could not start"),
      h("p", {}, humanError(error)),
      h("p", { class: "muted" }, "Start the desktop app from its launcher or with the Tauri development command."),
    ),
  );
}

function unlockLeftPanel() {
  const info = state.info || {};
  const profiles = Boolean(info.profilesEnabled);
  return h(
    "section",
    { class: "unlock-left" },
    h(
      "div",
      { class: "unlock-top" },
      h("div", { class: "wordmark" }, seal(27), h("span", {}, "pvm")),
      h("p", { class: "wordmark-sub" }, "local-first password manager"),
    ),
    h(
      "div",
      { class: "unlock-copy" },
      h(
        "h1",
        {},
        profiles ? "One vault." : "One file.",
        h("br"),
        "One key.",
        h("br"),
        "Nothing else.",
      ),
      h(
        "p",
        {},
        profiles
          ? "Each account is a separate encrypted vault on this machine. No sync service, no telemetry."
          : "Your logins live in a single encrypted file on this machine. No sync service, no telemetry.",
      ),
    ),
    h(
      "div",
      { class: "spec" },
      specRow("Encryption", "XChaCha20-Poly1305"),
      specRow("Key derivation", "Argon2id · 64 MiB"),
      specRow("Storage", profiles ? "one vault per account" : "one local file · 0600"),
    ),
    h(
      "div",
      { class: "unlock-foot" },
      h("span", {}, `pvm ${info.version || ""}`.trim()),
      h("span", {}, "format PVM1"),
    ),
    h("div", { class: "watermark" }, seal(440)),
  );
}

function mountUnlock(right) {
  app.replaceChildren(
    h("div", { class: "unlock" }, unlockLeftPanel(), h("div", { class: "unlock-right" }, right)),
  );
}

function renderUnlock() {
  stopTotp();
  stopIdle();
  state.el = null;
  state.entry = null;
  state.selected = null;
  state.view = "locked";
  state.dirty = false;

  const info = state.info || {};
  const exists = Boolean(info.exists);
  const path = info.vaultPath || "—";

  const password = secureField({
    label: "Master password",
    name: "password",
    autocomplete: exists ? "current-password" : "new-password",
    placeholder: exists ? "Your master password" : "At least 8 characters",
    autofocus: true,
  });

  let confirmPassword = null;
  let meter = null;
  if (!exists) {
    confirmPassword = secureField({
      label: "Repeat master password",
      name: "confirm",
      autocomplete: "new-password",
      placeholder: "Same password again",
    });
    meter = strengthMeter();
    password.input.addEventListener("input", () => meter.update(password.input.value));
  }

  const errorBox = h("div", { class: "form-error", hidden: true });
  const submit = h(
    "button",
    { class: "btn primary wide", type: "submit" },
    exists ? "Unlock vault" : "Create vault",
    icon(exists ? "arrow-right" : "key", 16),
  );

  const form = h(
    "form",
    { class: "unlock-form", novalidate: true },
    h("p", { class: "form-kicker" }, exists ? "Vault found" : "First run"),
    h("h2", {}, exists ? "Unlock your vault" : "Create your vault"),
    h(
      "p",
      { class: "form-sub" },
      exists
        ? `Enter the master password for ${info.vaultName || "your vault"}.`
        : "Choose a master password. It encrypts the file and is never stored anywhere.",
    ),
    password.field,
    confirmPassword ? confirmPassword.field : null,
    meter ? meter.node : null,
    exists
      ? h("p", { class: "form-note" }, "There is no recovery. Without the master password, the file stays sealed.")
      : h(
          "p",
          { class: "form-note" },
          "Use a long passphrase you don't use anywhere else. There is no recovery if you forget it.",
        ),
    errorBox,
    submit,
    h(
      "div",
      { class: "vault-meta" },
      h(
        "div",
        { class: "meta-line" },
        exists
          ? `${formatBytes(info.size)} · mode ${info.mode || "—"} · ${info.kdf || "unknown KDF"}`
          : "PVM1 · Argon2id, 64 MiB",
      ),
      h(
        "div",
        { class: "path-line" },
        h("span", {}, exists ? "Vault" : "Path"),
        h("code", { title: path }, path),
        h(
          "button",
          {
            class: "icon-btn",
            type: "button",
            "aria-label": "Copy vault path",
            title: "Copy vault path",
            onclick: () => copyText(path, "Vault path"),
          },
          icon("copy", 13),
        ),
      ),
    ),
  );

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const value = password.input.value;
    showError(errorBox, "");
    if (!value) {
      showError(errorBox, "Enter your master password.");
      password.input.focus();
      return;
    }
    if (!exists) {
      if ([...value].length < 8) {
        showError(errorBox, "Use at least 8 characters for the master password.");
        password.input.focus();
        return;
      }
      if (value !== confirmPassword.input.value) {
        showError(errorBox, "The passwords do not match.");
        confirmPassword.input.focus();
        return;
      }
    }

    setBusy(submit, true, exists ? "Unlocking…" : "Creating…");
    try {
      if (exists) {
        await invoke("unlock_vault", { password: value, accountId: null });
      } else {
        await invoke("init_vault", { password: value, accountId: null });
      }
      state.info = await appInfo(null);
      await enterVault();
    } catch (error) {
      showError(errorBox, humanError(error));
      setBusy(submit, false);
      password.input.focus();
      password.input.select();
    }
  });

  mountUnlock(form);
  form.addEventListener("input", () => showError(errorBox, ""));
  requestAnimationFrame(() => password.input.focus());
}

function specRow(label, value) {
  return h("div", { class: "spec-row" }, h("span", {}, label), h("span", {}, value));
}

// --------------------------------------------------------------- profiles

function vaultMeta(info, label = "Vault") {
  const path = info.vaultPath || "—";
  return h(
    "div",
    { class: "vault-meta" },
    info.exists
      ? h(
          "div",
          { class: "meta-line" },
          `${formatBytes(info.size)} · mode ${info.mode || "—"} · ${info.kdf || "unknown KDF"}`,
        )
      : null,
    h(
      "div",
      { class: "path-line" },
      h("span", {}, label),
      h("code", { title: path }, path),
      h(
        "button",
        {
          class: "icon-btn",
          type: "button",
          "aria-label": "Copy vault path",
          title: "Copy vault path",
          onclick: () => copyText(path, "Vault path"),
        },
        icon("copy", 13),
      ),
    ),
  );
}

function resetGateState() {
  stopTotp();
  stopIdle();
  state.el = null;
  state.entry = null;
  state.selected = null;
  state.view = "locked";
  state.dirty = false;
}

function renderAccountPicker() {
  resetGateState();
  state.accountId = null;
  state.selectedAccount = null;

  const rows = state.accounts.map((account) => {
    const lastUsed = account.lastUsedAt ? `Last used ${formatDate(account.lastUsedAt)}` : "New account";
    const detail = account.exists ? `${lastUsed} · ${formatBytes(account.size)}` : "Vault file missing";
    return h(
      "button",
      {
        class: `account-row${account.exists ? "" : " missing"}`,
        type: "button",
        onclick: () => selectAccount(account),
      },
      h("span", { class: "account-avatar" }, monogram(account.identifier)),
      h(
        "span",
        { class: "account-copy" },
        h("span", { class: "account-name" }, account.identifier),
        h("span", { class: "account-meta" }, detail),
      ),
      icon("chevron-right", 16),
    );
  });

  const right = h(
    "div",
    { class: "unlock-form" },
    h("p", { class: "form-kicker" }, "Local profiles"),
    h("h2", {}, "Choose an account"),
    h("p", { class: "form-sub" }, "Each account has its own vault file and master password."),
    h("div", { class: "account-list" }, ...rows),
    h(
      "button",
      {
        class: "btn ghost wide account-add",
        type: "button",
        onclick: () => renderCreateAccount(),
      },
      icon("plus", 15),
      "Add another account",
    ),
    h(
      "p",
      { class: "account-note" },
      "Account names are stored on this device so the picker can show them. Vault contents stay encrypted.",
    ),
  );

  mountUnlock(right);
}

async function selectAccount(account) {
  state.accountId = account.id;
  state.selectedAccount = account;
  try {
    state.info = await appInfo(account.id);
  } catch (error) {
    toast(humanError(error), "error");
    renderAccountPicker();
    return;
  }

  if (state.info.exists) {
    renderUnlockForm(account);
  } else {
    renderMissingAccount(account);
  }
}

function renderUnlockForm(account) {
  resetGateState();
  state.accountId = account.id;
  state.selectedAccount = account;

  const info = state.info || {};
  if (!info.exists) {
    renderMissingAccount(account);
    return;
  }

  const identifier = info.accountIdentifier || account.identifier;
  const password = secureField({
    label: "Master password",
    name: "password",
    autocomplete: "current-password",
    placeholder: "Your master password",
    autofocus: true,
  });
  const errorBox = h("div", { class: "form-error", hidden: true });
  const submit = h(
    "button",
    { class: "btn primary wide", type: "submit" },
    "Unlock vault",
    icon("arrow-right", 16),
  );

  const form = h(
    "form",
    { class: "unlock-form", novalidate: true },
    h("p", { class: "form-kicker" }, "Account"),
    h("h2", {}, "Unlock your vault"),
    h("p", { class: "form-sub" }, `Enter the master password for ${identifier}.`),
    password.field,
    h("p", { class: "form-note" }, "There is no recovery. Without this password, the file stays sealed."),
    errorBox,
    submit,
    h(
      "button",
      { class: "link-btn", type: "button", onclick: switchAccount },
      icon("arrow-left", 13),
      "Use a different account",
    ),
    vaultMeta(info),
  );

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    showError(errorBox, "");
    const value = password.input.value;
    if (!value) {
      showError(errorBox, "Enter your master password.");
      password.input.focus();
      return;
    }

    setBusy(submit, true, "Unlocking…");
    try {
      await invoke("unlock_vault", { password: value, accountId: account.id });
      state.info = await appInfo(account.id);
      await enterVault();
    } catch (error) {
      showError(errorBox, humanError(error));
      setBusy(submit, false);
      password.input.focus();
      password.input.select();
    }
  });
  form.addEventListener("input", () => showError(errorBox, ""));

  mountUnlock(form);
  requestAnimationFrame(() => password.input.focus());
}

function renderCreateAccount() {
  resetGateState();
  state.accountId = null;
  state.selectedAccount = null;
  state.profilesEnabled = true;

  const identifier = h("input", {
    type: "text",
    name: "identifier",
    placeholder: "you@example.com",
    autocomplete: "username",
    spellcheck: "false",
    maxlength: "200",
    "data-autofocus": true,
  });

  const password = secureField({
    label: "Master password",
    name: "password",
    autocomplete: "new-password",
    placeholder: "At least 8 characters",
  });
  const confirmPassword = secureField({
    label: "Repeat master password",
    name: "confirm",
    autocomplete: "new-password",
    placeholder: "Same password again",
  });
  const meter = strengthMeter();
  password.input.addEventListener("input", () => meter.update(password.input.value));

  const errorBox = h("div", { class: "form-error", hidden: true });
  const submit = h(
    "button",
    { class: "btn primary wide", type: "submit" },
    "Create account",
    icon("key", 16),
  );

  const form = h(
    "form",
    { class: "unlock-form", novalidate: true },
    h("p", { class: "form-kicker" }, state.accounts.length ? "New account" : "First run"),
    h("h2", {}, state.accounts.length ? "Add an account" : "Create your first account"),
    h(
      "p",
      { class: "form-sub" },
      "Use an email address or username. Each account gets its own vault file and master password.",
    ),
    h(
      "label",
      { class: "form-field" },
      h("span", {}, "Email or username"),
      h("div", { class: "input-wrap no-action" }, identifier),
    ),
    password.field,
    confirmPassword.field,
    meter.node,
    h(
      "p",
      { class: "form-note" },
      "The account name is stored on this device so the picker can show it. There is no recovery if you forget the master password.",
    ),
    errorBox,
    submit,
    state.accounts.length
      ? h(
          "button",
          { class: "link-btn", type: "button", onclick: renderAccountPicker },
          icon("arrow-left", 13),
          "Back to accounts",
        )
      : null,
  );

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    showError(errorBox, "");
    const name = identifier.value.trim();
    const value = password.input.value;

    if (!name) {
      showError(errorBox, "Enter an email address or username.");
      identifier.focus();
      return;
    }
    if ([...value].length < 8) {
      showError(errorBox, "Use at least 8 characters for the master password.");
      password.input.focus();
      return;
    }
    if (value !== confirmPassword.input.value) {
      showError(errorBox, "The passwords do not match.");
      confirmPassword.input.focus();
      return;
    }

    setBusy(submit, true, "Creating…");
    try {
      const info = await invoke("create_account", { identifier: name, password: value });
      state.info = info;
      state.profilesEnabled = true;
      state.accountId = info.accountId;
      state.accounts = await invoke("list_accounts");
      state.selectedAccount =
        state.accounts.find((account) => account.id === info.accountId) || {
          id: info.accountId,
          identifier: name,
        };
      await enterVault();
      toast(`Account “${name}” created.`);
    } catch (error) {
      showError(errorBox, humanError(error));
      setBusy(submit, false);
      identifier.focus();
    }
  });
  form.addEventListener("input", () => showError(errorBox, ""));

  mountUnlock(form);
  requestAnimationFrame(() => identifier.focus());
}

function renderMissingAccount(account) {
  resetGateState();
  state.accountId = account.id;
  state.selectedAccount = account;

  const info = state.info || {};
  const password = secureField({
    label: "New master password",
    name: "password",
    autocomplete: "new-password",
    placeholder: "At least 8 characters",
    autofocus: true,
  });
  const confirmPassword = secureField({
    label: "Repeat master password",
    name: "confirm",
    autocomplete: "new-password",
    placeholder: "Same password again",
  });
  const meter = strengthMeter();
  password.input.addEventListener("input", () => meter.update(password.input.value));

  const errorBox = h("div", { class: "form-error", hidden: true });
  const submit = h(
    "button",
    { class: "btn primary wide", type: "submit" },
    "Create vault",
    icon("key", 16),
  );

  const form = h(
    "form",
    { class: "unlock-form", novalidate: true },
    h("p", { class: "form-kicker" }, "Account"),
    h("h2", {}, "Vault file missing"),
    h(
      "p",
      { class: "form-sub" },
      `There is no vault at this account's path. Create a new one for ${account.identifier}.`,
    ),
    password.field,
    confirmPassword.field,
    meter.node,
    h("p", { class: "form-note" }, "This creates a new, empty vault. It cannot recover a deleted file."),
    errorBox,
    submit,
    h(
      "button",
      { class: "link-btn", type: "button", onclick: renderAccountPicker },
      icon("arrow-left", 13),
      "Back to accounts",
    ),
    vaultMeta({ ...info, vaultPath: info.vaultPath || account.vaultPath }, "Path"),
  );

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    showError(errorBox, "");
    const value = password.input.value;
    if ([...value].length < 8) {
      showError(errorBox, "Use at least 8 characters for the master password.");
      password.input.focus();
      return;
    }
    if (value !== confirmPassword.input.value) {
      showError(errorBox, "The passwords do not match.");
      confirmPassword.input.focus();
      return;
    }

    setBusy(submit, true, "Creating…");
    try {
      const info = await invoke("init_vault", { password: value, accountId: account.id });
      state.info = info;
      state.accountId = info.accountId;
      state.accounts = await invoke("list_accounts");
      await enterVault();
      toast(`Vault created for “${account.identifier}”.`);
    } catch (error) {
      showError(errorBox, humanError(error));
      setBusy(submit, false);
      password.input.focus();
    }
  });
  form.addEventListener("input", () => showError(errorBox, ""));

  mountUnlock(form);
  requestAnimationFrame(() => password.input.focus());
}

async function switchAccount() {
  if (state.modal) state.modal.close();

  if (state.view === "edit" && state.dirty) {
    const discard = await confirmDialog({
      title: "Discard changes?",
      body: h("p", {}, "Switching accounts will discard your unsaved edits."),
      confirmLabel: "Discard changes",
      danger: true,
    });
    if (!discard) return;
  }

  if (state.info && state.info.unlocked) {
    try {
      await invoke("lock_vault");
    } catch (error) {
      toast(humanError(error), "error");
      return;
    }
  }

  stopTotp();
  stopIdle();
  state.entry = null;
  state.selected = null;
  state.entries = [];
  state.view = "locked";
  state.dirty = false;
  state.accountId = null;
  state.selectedAccount = null;

  try {
    state.accounts = await invoke("list_accounts");
    state.info = await appInfo(null);
  } catch (error) {
    renderFatal(error);
    return;
  }

  if (state.accounts.length) {
    renderAccountPicker();
  } else {
    renderCreateAccount();
  }
}

// -------------------------------------------------------------------- shell

async function enterVault() {
  state.entries = await invoke("list_entries");
  if (!state.info || !state.info.unlocked) state.info = await appInfo();
  if (state.info.accountId) state.accountId = state.info.accountId;
  state.profilesEnabled = Boolean(state.info.profilesEnabled);
  if (state.profilesEnabled) {
    try {
      state.accounts = await invoke("list_accounts");
    } catch {
      // The account list is only needed for switching; keep the open vault usable.
    }
  }
  state.view = "detail";
  state.query = "";
  state.selected = null;
  state.entry = null;
  state.revealed = false;
  state.dirty = false;
  state.pane = "list";

  renderShell();
  if (state.entries.length) {
    await selectEntry(state.entries[0].name, { focus: false, show: false });
  } else {
    renderDetail();
  }
  resetIdle();
  // On touch devices focusing the search box would pop up the keyboard.
  if (state.el && state.el.search && !coarsePointer.matches) state.el.search.focus();
}

function renderShell() {
  const search = h("input", {
    type: "search",
    placeholder: "Search entries",
    "aria-label": "Search entries",
    spellcheck: "false",
    autocomplete: "off",
  });
  let searchTimer = null;
  const list = h("div", { class: "entry-list", role: "listbox", "aria-label": "Entries" });
  const meta = h("span", { class: "foot-meta" }, "");

  const newButton = h(
    "button",
    { class: "new-btn", type: "button", onclick: requestNewEntry },
    icon("plus", 16),
    h("span", {}, "New entry"),
    h("span", { class: "kbd" }, `${MOD} N`),
  );

  const searchBox = h(
    "div",
    { class: "search" },
    icon("search", 15),
    search,
    h("span", { class: "kbd" }, `${MOD} K`),
  );

  const sidebar = h(
    "aside",
    { class: "sidebar" },
    h(
      "div",
      { class: "sidebar-head" },
      h(
        "div",
        { class: "brand-block" },
        h("div", { class: "brand" }, seal(24), h("span", {}, "pvm")),
        state.info && state.info.accountIdentifier
          ? h(
              "div",
              { class: "account-line", title: state.info.accountIdentifier },
              icon("user", 11),
              h("span", {}, state.info.accountIdentifier),
            )
          : null,
      ),
      h(
        "button",
        {
          class: "btn ghost small lock-btn",
          type: "button",
          title: `Lock vault (${MOD}+L)`,
          onclick: () => lockVault("Vault locked."),
        },
        icon("lock", 14),
        h("span", {}, "Lock"),
      ),
    ),
    searchBox,
    newButton,
    list,
    h(
      "div",
      { class: "sidebar-foot" },
      meta,
      h("span", { class: "foot-format" }, `PVM${state.info && state.info.format ? state.info.format : 1}`),
      h(
        "button",
        {
          class: "icon-btn",
          type: "button",
          "aria-label": "Generate a password",
          title: "Generate a password",
          onclick: () => openGenerator(),
        },
        icon("key", 16),
      ),
      h(
        "button",
        {
          class: "icon-btn",
          type: "button",
          "aria-label": "Vault settings",
          title: "Vault settings",
          onclick: openSettings,
        },
        icon("settings", 16),
      ),
    ),
  );

  const main = h("main", { class: "main", id: "main", tabindex: "-1" });

  search.addEventListener("input", () => {
    state.query = search.value;
    renderList();
    clearTimeout(searchTimer);
    if (state.view !== "detail") return;
    searchTimer = setTimeout(() => {
      if (!state.info || !state.info.unlocked || state.view !== "detail") return;
      if (!state.query.trim()) return;
      const matches = filteredEntries();
      if (matches.length && !matches.some((entry) => entry.name === state.selected)) {
        selectEntry(matches[0].name, { focus: false, show: false });
      }
    }, 160);
  });
  search.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      search.value = "";
      state.query = "";
      renderList();
      search.blur();
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      const first = list.querySelector(".entry-row:not([hidden])");
      if (first) first.click();
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      const first = list.querySelector(".entry-row:not([hidden])");
      if (first) first.focus();
    }
  });
  list.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const rows = [...list.querySelectorAll(".entry-row:not([hidden])")];
    const index = rows.indexOf(document.activeElement);
    if (index === -1) return;
    event.preventDefault();
    const next = rows[index + (event.key === "ArrowDown" ? 1 : -1)];
    if (next) next.focus();
  });

  const shell = h("div", { class: "shell", "data-pane": state.pane }, sidebar, main);
  app.replaceChildren(shell);
  state.el = { shell, search, list, main, meta, empty: null };
  state.listSource = null;
  renderList();
  renderDetail();
}

function updateShellMeta() {
  if (!state.el) return;
  const total = state.entries.length;
  state.el.meta.textContent = `${total} ${total === 1 ? "entry" : "entries"} · ${formatBytes(
    state.info ? state.info.size : null,
  )}`;
}

function entryHaystack(entry) {
  return [entry.name, entry.username, entry.url]
    .filter(Boolean)
    .join("\n")
    .toLowerCase();
}

function filteredEntries() {
  const query = state.query.trim().toLowerCase();
  if (!query) return state.entries;
  return state.entries.filter((entry) => entryHaystack(entry).includes(query));
}

function entryRow(entry) {
  return h(
    "button",
    {
      class: "entry-row",
      type: "button",
      role: "option",
      "aria-selected": "false",
      onclick: () => selectEntry(entry.name),
    },
    h("span", { class: "monogram" }, monogram(entry.name)),
    h(
      "span",
      { class: "entry-text" },
      h("span", { class: "entry-name" }, entry.name),
      h("span", { class: "entry-sub" }, entry.username || prettyUrl(entry.url) || "No username"),
    ),
    entry.hasTotp ? h("span", { class: "totp-dot", title: "Has a one-time code" }) : h("span"),
  );
}

// Rows are built once per entry list and then filtered and highlighted in
// place, so typing in the search box or changing the selection never
// recreates the DOM for the whole vault.
function renderList() {
  if (!state.el) return;

  if (state.listSource !== state.entries) {
    state.rows = new Map();
    const fragment = document.createDocumentFragment();
    for (const entry of state.entries) {
      const row = entryRow(entry);
      state.rows.set(entry.name, { row, haystack: entryHaystack(entry) });
      fragment.append(row);
    }
    state.el.empty = h("p", { class: "list-empty", hidden: true });
    fragment.append(state.el.empty);
    state.el.list.replaceChildren(fragment);
    state.listSource = state.entries;
  }

  const query = state.query.trim().toLowerCase();
  let shown = 0;
  for (const [name, { row, haystack }] of state.rows) {
    const match = !query || haystack.includes(query);
    if (row.hidden === match) row.hidden = !match;
    if (match) shown += 1;
    const active = name === state.selected;
    if (row.classList.contains("active") !== active) {
      row.classList.toggle("active", active);
      row.setAttribute("aria-selected", active ? "true" : "false");
    }
  }

  state.el.empty.hidden = shown > 0;
  if (!shown) {
    state.el.empty.textContent = state.entries.length ? "No entries match that search." : "No entries.";
  }
  updateShellMeta();
}

function scrollSelectedIntoView() {
  const current = state.rows.get(state.selected);
  if (current && !current.row.hidden) current.row.scrollIntoView({ block: "nearest" });
}

// -------------------------------------------------------------------- panes

// On narrow screens the entry list and the entry itself are separate screens.
// Opening an entry pushes a history state so the Android back button (and the
// in-app back button) returns to the list instead of closing the app.

function onMainHistoryState() {
  return Boolean(history.state && history.state.pvmPane === "main");
}

function pushMainHistory() {
  if (isCompact() && !onMainHistoryState()) history.pushState({ pvmPane: "main" }, "");
}

function setPane(pane) {
  state.pane = pane;
  if (state.el) state.el.shell.dataset.pane = pane;
  if (pane === "main") {
    pushMainHistory();
    if (state.el && isCompact()) state.el.main.scrollTop = 0;
  }
}

async function leaveMain() {
  if (state.view === "edit" && state.dirty) {
    const discard = await confirmDialog({
      title: "Discard changes?",
      body: h("p", {}, "Your edits have not been saved to the vault."),
      confirmLabel: "Discard changes",
      danger: true,
    });
    if (!discard) return false;
    state.dirty = false;
  }
  if (state.view === "edit") {
    state.view = "detail";
    renderDetail();
  }
  setPane("list");
  requestAnimationFrame(scrollSelectedIntoView);
  return true;
}

function goBack() {
  if (onMainHistoryState()) history.back();
  else leaveMain();
}

window.addEventListener("popstate", async () => {
  if (state.modal) {
    state.modal.close();
    if (state.pane === "main") pushMainHistory();
    return;
  }
  if (state.pane !== "main" || !state.el) return;
  const left = await leaveMain();
  if (!left) pushMainHistory();
});

function backButton() {
  return h(
    "button",
    { class: "btn ghost small back-btn", type: "button", onclick: goBack },
    icon("arrow-left", 14),
    "Entries",
  );
}

// ------------------------------------------------------------------- detail

async function selectEntry(name, { focus = true, show = true } = {}) {
  if (state.view === "edit" && state.dirty) {
    const discard = await confirmDialog({
      title: "Discard changes?",
      body: h("p", {}, "You have unsaved changes in this entry. Switching entries will discard them."),
      confirmLabel: "Discard changes",
      danger: true,
    });
    if (!discard) return;
    state.dirty = false;
  }

  try {
    state.entry = await invoke("get_entry", { name });
  } catch (error) {
    toast(humanError(error), "error");
    return;
  }

  state.selected = name;
  state.view = "detail";
  state.revealed = false;
  renderList();
  renderDetail();
  if (show) setPane("main");
  if (focus && state.el) state.el.main.focus({ preventScroll: true });
}

function renderDetail() {
  if (!state.el) return;
  stopTotp();

  if (!state.entry) {
    state.el.main.replaceChildren(emptyDetail());
    return;
  }

  const entry = state.entry;

  const passwordText = h(
    "span",
    { class: `secret${state.revealed ? " revealed" : ""}` },
    entry.password ? (state.revealed ? entry.password : MASK) : "Not set",
  );

  const revealButton = entry.password
    ? h(
        "button",
        {
          class: "icon-btn copy-btn",
          type: "button",
          "aria-label": state.revealed ? "Hide password" : "Show password",
          title: state.revealed ? "Hide password" : "Show password",
          "aria-pressed": state.revealed ? "true" : "false",
          onclick: () => {
            state.revealed = !state.revealed;
            passwordText.textContent = state.revealed ? entry.password : MASK;
            passwordText.classList.toggle("revealed", state.revealed);
            revealButton.replaceChildren(icon(state.revealed ? "eye-off" : "eye", 15));
            revealButton.setAttribute("aria-label", state.revealed ? "Hide password" : "Show password");
            revealButton.setAttribute("aria-pressed", state.revealed ? "true" : "false");
          },
        },
        icon(state.revealed ? "eye-off" : "eye", 15),
      )
    : null;

  const copyPassword = entry.password ? copyButton("password", "Password") : null;
  const copyCode = entry.totp ? copyButton("totp", "Code") : null;

  const totpValue = entry.totp
    ? h(
        "div",
        { class: "totp-panel" },
        h(
          "div",
          { class: "totp-main" },
          h("span", { class: "totp-code" }, "••• •••"),
          h("span", { class: "totp-remaining" }, "syncing…"),
        ),
        h(
          "span",
          { class: "totp-ring", "aria-hidden": "true" },
          h("span", {
            html: '<svg viewBox="0 0 40 40"><circle class="totp-ring-track" cx="20" cy="20" r="17"/><circle class="totp-ring-progress" cx="20" cy="20" r="17"/></svg>',
          }),
        ),
      )
    : h("span", { class: "muted" }, "Not set");

  const totpActions = entry.totp
    ? copyCode
    : h(
        "button",
        { class: "btn ghost small", type: "button", onclick: () => openEditor(entry) },
        icon("key", 13),
        "Add one",
      );
  const article = h(
    "article",
    { class: "detail" },
    h("nav", { class: "pane-nav" }, backButton()),
    h(
      "header",
      { class: "detail-head" },
      h(
        "div",
        { class: "detail-identity" },
        h("h1", { class: "entry-title" }, entry.name),
        entry.url
          ? h(
              "button",
              {
                class: "entry-url",
                type: "button",
                title: `Open ${entry.url}`,
                onclick: () => openUrl(entry.url),
              },
              icon(prettyUrl(entry.url) ? "globe" : "external-link", 13),
              prettyUrl(entry.url),
            )
          : h("span", { class: "entry-url muted" }, "No website"),
      ),
      h(
        "div",
        { class: "detail-actions" },
        h(
          "button",
          { class: "btn ghost small", type: "button", onclick: () => openEditor(entry) },
          icon("edit", 14),
          "Edit",
        ),
        h(
          "button",
          {
            class: "icon-btn danger-icon",
            type: "button",
            "aria-label": "Delete entry",
            title: "Delete entry",
            onclick: deleteEntry,
          },
          icon("trash", 16),
        ),
      ),
    ),
    h(
      "div",
      { class: "fields" },
      fieldRow(
        "Username",
        entry.username ? h("span", { class: "mono" }, entry.username) : h("span", { class: "muted" }, "Not set"),
        entry.username ? copyButton("username", "Username") : null,
      ),
      fieldRow("Password", passwordText, [revealButton, copyPassword]),
      fieldRow(
        "Website",
        entry.url
          ? h(
              "button",
              { class: "entry-url", type: "button", title: `Open ${entry.url}`, onclick: () => openUrl(entry.url) },
              h("span", { class: "mono" }, entry.url),
            )
          : h("span", { class: "muted" }, "Not set"),
        entry.url
          ? [
              copyButton("url", "Website"),
              h(
                "button",
                {
                  class: "icon-btn copy-btn",
                  type: "button",
                  "aria-label": "Open website",
                  title: "Open website",
                  onclick: () => openUrl(entry.url),
                },
                icon("external-link", 15),
              ),
            ]
          : null,
      ),
      fieldRow("One-time code", totpValue, totpActions),
      fieldRow(
        "Notes",
        entry.notes ? h("div", { class: "notes" }, entry.notes) : h("span", { class: "muted" }, "No notes"),
        entry.notes ? copyButton("notes", "Notes") : null,
      ),
    ),
    h(
      "footer",
      { class: "detail-meta" },
      h("span", {}, `Created ${formatDate(entry.createdAt)}`),
      h("span", {}, `Updated ${formatDate(entry.updatedAt)}`),
    ),
  );

  state.el.main.replaceChildren(article);
  if (entry.totp) startTotp();
}

function fieldRow(label, value, actions) {
  return h(
    "div",
    { class: "field-row" },
    h("div", { class: "field-label" }, label),
    h("div", { class: "field-value" }, value),
    actions ? h("div", { class: "field-actions" }, actions) : null,
  );
}

function copyButton(field, label) {
  const button = h(
    "button",
    {
      class: "icon-btn copy-btn",
      type: "button",
      "aria-label": `Copy ${label.toLowerCase()}`,
      title: `Copy ${label.toLowerCase()}`,
      onclick: () => copyField(field, label, button),
    },
    icon("copy", 15),
  );
  return button;
}

function emptyDetail() {
  if (!state.entries.length) {
    return h(
      "section",
      { class: "empty" },
      h("span", { class: "seal-hero" }, seal(84)),
      h("h2", {}, "Your vault is empty"),
      h(
        "p",
        {},
        "Add your first login. It will be encrypted into the vault file the moment you save it.",
      ),
      h(
        "div",
        { class: "empty-actions" },
        h("button", { class: "btn primary", type: "button", onclick: requestNewEntry }, icon("plus", 16), "Add an entry"),
      ),
    );
  }

  return h(
    "section",
    { class: "empty" },
    h("span", { class: "seal-hero quiet" }, seal(84)),
    h("h2", {}, "Select an entry"),
    h("p", {}, "Pick a login from the list, or start a new one."),
    h(
      "div",
      { class: "empty-actions" },
      h("button", { class: "btn ghost", type: "button", onclick: requestNewEntry }, icon("plus", 16), "New entry"),
    ),
  );
}

// ------------------------------------------------------------------- editor

async function requestNewEntry() {
  if (state.view === "edit" && state.dirty) {
    const discard = await confirmDialog({
      title: "Discard changes?",
      body: h("p", {}, "You have unsaved changes. Start a new entry and discard them?"),
      confirmLabel: "Discard changes",
      danger: true,
    });
    if (!discard) return;
    state.dirty = false;
  }
  await openEditor(null);
}

async function openEditor(entry) {
  let generated = "";
  if (!entry) {
    try {
      const result = await invoke("generate_password", {
        length: 24,
        symbols: true,
        avoidAmbiguous: false,
      });
      generated = result.password;
    } catch (error) {
      toast(humanError(error), "error");
    }
  }

  state.editorInitial = {
    name: entry ? entry.name : "",
    username: entry ? entry.username || "" : "",
    password: entry ? entry.password || "" : generated,
    url: entry ? entry.url || "" : "",
    notes: entry ? entry.notes || "" : "",
    totp: entry ? entry.totp || "" : "",
  };
  state.view = "edit";
  state.dirty = false;
  renderEditor(entry, state.editorInitial);
}

function readEditor(form) {
  return {
    name: form.elements.name.value,
    username: form.elements.username.value,
    password: form.elements.password.value,
    url: form.elements.url.value,
    notes: form.elements.notes.value,
    totp: form.elements.totp.value,
  };
}

function renderEditor(entry, initial) {
  stopTotp();

  const errorBox = h("div", { class: "form-error", hidden: true });
  const save = h("button", { class: "btn primary", type: "submit" }, icon("check", 15), entry ? "Save changes" : "Add entry");
  const cancel = h("button", { class: "btn ghost", type: "button", onclick: cancelEditor }, "Cancel");

  const generate = h(
    "button",
    {
      class: "btn ghost",
      type: "button",
      onclick: () => openGenerator({ onUse: (password) => {
        form.elements.password.value = password;
        markDirty();
      } }),
    },
    icon("key", 13),
    "Generate",
  );

  const passwordInput = h("input", {
    class: "mono-input",
    type: "password",
    name: "password",
    value: initial.password,
    placeholder: "Set a password",
    autocomplete: "off",
    spellcheck: "false",
    "aria-label": "Password",
  });

  const revealPassword = h(
    "button",
    {
      class: "icon-btn secret-toggle",
      type: "button",
      "aria-label": "Show password",
      title: "Show password",
      "aria-pressed": "false",
      onclick: () => {
        const showing = passwordInput.type === "password";
        passwordInput.type = showing ? "text" : "password";
        revealPassword.replaceChildren(icon(showing ? "eye-off" : "eye", 15));
        revealPassword.setAttribute("aria-label", showing ? "Hide password" : "Show password");
        revealPassword.setAttribute("title", showing ? "Hide password" : "Show password");
        revealPassword.setAttribute("aria-pressed", showing ? "true" : "false");
        passwordInput.focus();
      },
    },
    icon("eye", 15),
  );

  const form = h(
    "form",
    { class: "editor-form", novalidate: true },
    h(
      "div",
      { class: "form-grid" },
      h(
        "label",
        {},
        h("span", {}, "Name"),
        h("input", {
          name: "name",
          value: initial.name,
          placeholder: "github",
          maxlength: 200,
          autocomplete: "off",
          spellcheck: "false",
          "data-autofocus": true,
        }),
      ),
      h(
        "label",
        {},
        h("span", {}, "Username"),
        h("input", {
          name: "username",
          value: initial.username,
          placeholder: "you@example.com",
          autocomplete: "off",
          spellcheck: "false",
        }),
      ),
      h(
        "label",
        { class: "span2" },
        h("span", {}, "Password"),
        h(
          "div",
          { class: "secret-field" },
          passwordInput,
          h("div", { class: "secret-actions" }, revealPassword, generate),
        ),
      ),
      h(
        "label",
        { class: "span2" },
        h("span", {}, "Website"),
        h("input", {
          name: "url",
          value: initial.url,
          placeholder: "https://example.com",
          autocomplete: "off",
          spellcheck: "false",
        }),
      ),
      h(
        "label",
        { class: "span2" },
        h("span", {}, "One-time code secret"),
        h("input", {
          class: "mono-input",
          name: "totp",
          value: initial.totp,
          placeholder: "Base32 secret or otpauth:// URI",
          autocomplete: "off",
          spellcheck: "false",
          "aria-label": "One-time code secret",
          "aria-describedby": "entry-totp-hint",
        }),
        h(
          "span",
          { class: "field-hint", id: "entry-totp-hint" },
          "Stored encrypted. Accepts a base32 secret or a full otpauth:// URI.",
        ),
      ),
      h(
        "label",
        { class: "span2" },
        h("span", {}, "Notes"),
        h("textarea", {
          name: "notes",
          placeholder: "Recovery codes, security questions, anything you want to keep with this login.",
          spellcheck: "false",
        }, initial.notes),
      ),
    ),
    h("div", { class: "form-foot" }, errorBox, cancel, save),
  );

  function markDirty() {
    state.dirty = JSON.stringify(readEditor(form)) !== JSON.stringify(state.editorInitial);
  }

  form.addEventListener("input", markDirty);
  form.addEventListener("input", () => showError(errorBox, ""));

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    showError(errorBox, "");
    const values = readEditor(form);
    if (!values.name.trim()) {
      showError(errorBox, "Give this entry a name.");
      form.elements.name.focus();
      return;
    }

    setBusy(save, true, "Saving…");
    try {
      const saved = await invoke("save_entry", {
        input: {
          originalName: entry ? entry.name : null,
          name: values.name,
          username: values.username,
          password: values.password,
          url: values.url,
          notes: values.notes,
          totp: values.totp,
        },
      });
      state.entry = saved;
      state.selected = saved.name;
      state.view = "detail";
      state.revealed = false;
      state.dirty = false;
      state.entries = await invoke("list_entries");
      await refreshInfo();
      renderList();
      renderDetail();
      toast(entry ? `Saved “${saved.name}”.` : `Added “${saved.name}”.`);
    } catch (error) {
      showError(errorBox, humanError(error));
      setBusy(save, false);
      form.elements.name.focus();
    }
  });

  const article = h(
    "article",
    { class: "editor" },
    h("nav", { class: "pane-nav" }, backButton()),
    h(
      "header",
      { class: "editor-head" },
      h("h1", {}, entry ? "Edit entry" : "New entry"),
      h(
        "p",
        { class: "editor-sub" },
        entry
          ? "Change any field. The vault is re-encrypted when you save."
          : "The generated password is a suggestion — replace it if you prefer.",
      ),
    ),
    form,
  );

  state.el.main.replaceChildren(article);
  setPane("main");
  // Selection stays on the previously viewed entry; the editor is the focus.
  // On touch devices, wait for the user to tap a field instead of raising the
  // keyboard over the form.
  if (coarsePointer.matches) return;
  requestAnimationFrame(() => {
    const target = form.querySelector("[data-autofocus]");
    if (target) {
      target.focus();
      target.select();
    }
  });
}

async function cancelEditor() {
  if (state.dirty) {
    const discard = await confirmDialog({
      title: "Discard changes?",
      body: h("p", {}, "Your edits have not been saved to the vault."),
      confirmLabel: "Discard changes",
      danger: true,
    });
    if (!discard) return;
  }
  state.dirty = false;
  state.view = "detail";
  renderDetail();
  // A cancelled new entry has nothing to show on a phone; return to the list.
  if (!state.entry && state.pane === "main") goBack();
}

// ------------------------------------------------------------------ actions

async function copyField(field, label, button) {
  if (!state.selected) return;
  try {
    const result = await invoke("copy_field", {
      name: state.selected,
      field,
      clearAfter: CLIPBOARD_SECONDS,
    });
    toast(`${label} copied. Clipboard clears in ${result.seconds} seconds.`);
    if (button) flashCopied(button);
  } catch (error) {
    toast(humanError(error), "error");
  }
}

async function copyText(text, label, button) {
  try {
    const result = await invoke("copy_text", { text, clearAfter: CLIPBOARD_SECONDS });
    toast(`${label} copied. Clipboard clears in ${result.seconds} seconds.`);
    if (button) flashCopied(button);
  } catch (error) {
    toast(humanError(error), "error");
  }
}

function flashCopied(button) {
  if (!button || !button.isConnected) return;
  const original = [...button.childNodes];
  button.classList.add("copied");
  button.replaceChildren(icon("check", 15));
  setTimeout(() => {
    if (!button.isConnected) return;
    button.classList.remove("copied");
    button.replaceChildren(...original);
  }, 1200);
}

async function openUrl(url) {
  const trimmed = String(url || "").trim();
  if (!trimmed) return;
  const target = /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`;
  try {
    await invoke("open_url", { url: target });
  } catch (error) {
    toast(humanError(error), "error");
  }
}

async function deleteEntry() {
  if (!state.entry) return;
  const name = state.entry.name;
  const confirmed = await confirmDialog({
    title: `Delete “${name}”?`,
    body: h(
      "p",
      {},
      "This removes the entry from the vault. The file is rewritten immediately and the deletion cannot be undone.",
    ),
    confirmLabel: "Delete entry",
    danger: true,
  });
  if (!confirmed) return;

  try {
    await invoke("delete_entry", { name });
  } catch (error) {
    toast(humanError(error), "error");
    return;
  }

  const index = state.entries.findIndex((entry) => entry.name === name);
  state.entries = state.entries.filter((entry) => entry.name !== name);
  state.entry = null;
  state.selected = null;
  await refreshInfo();
  renderList();

  if (state.entries.length) {
    const next = state.entries[Math.min(index, state.entries.length - 1)];
    await selectEntry(next.name, { focus: false, show: false });
  } else {
    renderDetail();
  }
  if (state.pane === "main") goBack();
  toast(`Deleted “${name}”.`);
}

async function refreshInfo() {
  try {
    state.info = await appInfo();
    updateShellMeta();
  } catch {
    // Metadata is cosmetic; keep the current view.
  }
}

// -------------------------------------------------------------------- totp

// The backend computes each code; between period boundaries the countdown is
// painted locally, so the IPC bridge is called once per period rather than
// once per second, and not at all while the window is hidden.
const TOTP_CIRCUMFERENCE = 2 * Math.PI * 17;

function startTotp() {
  stopTotp();
  if (!state.entry || !state.entry.totp || !state.el) return;
  const name = state.entry.name;
  const root = state.el.main;
  const nodes = {
    code: root.querySelector(".totp-code"),
    remaining: root.querySelector(".totp-remaining"),
    progress: root.querySelector(".totp-ring-progress"),
  };
  if (!nodes.code) return;
  if (nodes.progress) nodes.progress.style.strokeDasharray = String(TOTP_CIRCUMFERENCE);

  let deadline = 0;
  let period = 30;
  let fetching = false;
  const current = () => state.view === "detail" && state.selected === name && nodes.code.isConnected;

  const paintRemaining = (seconds) => {
    if (nodes.remaining) nodes.remaining.textContent = `${seconds}s`;
    if (nodes.progress) {
      nodes.progress.style.strokeDashoffset = String(TOTP_CIRCUMFERENCE * (1 - seconds / period));
    }
  };

  const refresh = async () => {
    fetching = true;
    try {
      const totp = await invoke("totp_for", { name });
      if (!current()) return;
      period = totp.period || 30;
      // `remaining` counts from the backend's whole-second clock reading.
      deadline = (Math.floor(Date.now() / 1000) + totp.remaining) * 1000;
      const middle = Math.ceil(totp.code.length / 2);
      nodes.code.textContent = `${totp.code.slice(0, middle)} ${totp.code.slice(middle)}`;
      paintRemaining(totp.remaining);
    } catch {
      paintTotpError(nodes);
      stopTotp();
    } finally {
      fetching = false;
    }
  };

  const tick = () => {
    if (!current()) {
      stopTotp();
      return;
    }
    if (document.hidden || fetching) return;
    const seconds = Math.ceil((deadline - Date.now()) / 1000);
    if (seconds <= 0) refresh();
    else paintRemaining(seconds);
  };

  state.totpTick = tick;
  refresh();
  state.totpTimer = setInterval(tick, 1000);
}

function stopTotp() {
  if (state.totpTimer) {
    clearInterval(state.totpTimer);
    state.totpTimer = null;
  }
  state.totpTick = null;
}

function paintTotpError(nodes) {
  if (nodes.code) nodes.code.textContent = "Unavailable";
  if (nodes.remaining) nodes.remaining.textContent = "check the secret";
  if (nodes.progress) nodes.progress.style.strokeDashoffset = String(TOTP_CIRCUMFERENCE);
}

// ---------------------------------------------------------------- generator

async function openGenerator({ onUse = null } = {}) {
  const options = { length: 24, symbols: true, avoidAmbiguous: false };
  let password = "";
  let pending = Promise.resolve();

  const output = h("code", { class: "generator-code" }, "");
  const entropyBits = h("span", {}, "—");
  const entropyBar = h("i");
  const lengthLabel = h("span", {}, "24 characters");

  const regenerate = () => {
    pending = (async () => {
      try {
        const result = await invoke("generate_password", {
          length: options.length,
          symbols: options.symbols,
          avoidAmbiguous: options.avoidAmbiguous,
        });
        password = result.password;
        output.textContent = password;
        entropyBits.textContent = `${Math.round(result.entropyBits)} bits`;
        entropyBar.style.width = `${Math.min(100, (result.entropyBits / 128) * 100)}%`;
      } catch (error) {
        toast(humanError(error), "error");
      }
    })();
    return pending;
  };

  const length = h("input", {
    class: "range",
    type: "range",
    min: "8",
    max: "64",
    step: "1",
    value: String(options.length),
    "aria-label": "Password length",
  });
  length.addEventListener("input", () => {
    options.length = Number(length.value);
    lengthLabel.textContent = `${options.length} characters`;
  });
  length.addEventListener("change", regenerate);

  const symbols = h("input", { type: "checkbox", checked: true });
  symbols.addEventListener("change", () => {
    options.symbols = symbols.checked;
    regenerate();
  });

  const unambiguous = h("input", { type: "checkbox", checked: false });
  unambiguous.addEventListener("change", () => {
    options.avoidAmbiguous = unambiguous.checked;
    regenerate();
  });

  const body = h(
    "div",
    {},
    h(
      "div",
      { class: "gen-output" },
      output,
      h(
        "button",
        { class: "icon-btn", type: "button", "aria-label": "Generate another", title: "Generate another", onclick: regenerate },
        icon("refresh", 16),
      ),
    ),
    h(
      "div",
      { class: "gen-controls" },
      h(
        "div",
        {},
        h("div", { class: "range-row" }, h("span", {}, "Length"), lengthLabel),
        length,
      ),
      h("label", { class: "check-row" }, symbols, h("span", {}, "Include symbols")),
      h("label", { class: "check-row" }, unambiguous, h("span", {}, "Avoid ambiguous characters (I l 1 O 0 o)")),
      h(
        "div",
        {},
        h("div", { class: "entropy" }, h("span", {}, "Estimated entropy"), entropyBits),
        h("div", { class: "entropy-bar" }, entropyBar),
      ),
    ),
  );

  const actions = [];
  if (onUse) {
    actions.push(
      h(
        "button",
        {
          class: "btn ghost",
          type: "button",
          onclick: async () => {
            await pending;
            if (password) copyText(password, "Password");
          },
        },
        icon("copy", 14),
        "Copy",
      ),
    );
    actions.push(
      h(
        "button",
        {
          class: "btn primary",
          type: "button",
          "data-autofocus": true,
          onclick: async () => {
            await pending;
            if (!password || !state.modal) return;
            onUse(password);
            state.modal.close();
          },
        },
        icon("check", 14),
        "Use password",
      ),
    );
  } else {
    actions.push(
      h(
        "button",
        {
          class: "btn primary",
          type: "button",
          "data-autofocus": true,
          onclick: async () => {
            await pending;
            if (!password) return;
            copyText(password, "Password");
            if (state.modal) state.modal.close();
          },
        },
        icon("copy", 14),
        "Copy password",
      ),
    );
  }

  await regenerate();
  openModal({
    title: "Generate a password",
    subtitle: "Made locally with the operating system's random source.",
    body,
    actions,
    width: 470,
  });
}

// ------------------------------------------------------------------ settings

async function openSettings() {
  try {
    state.info = await appInfo();
  } catch (error) {
    toast(humanError(error), "error");
    return;
  }

  const info = state.info;
  const rows = [
    ...(info.profilesEnabled && info.accountIdentifier
      ? [["Account", info.accountIdentifier]]
      : []),
    ["File", info.vaultPath],
    ["Format", info.format ? `PVM${info.format}` : "—"],
    ["Size", formatBytes(info.size)],
    ["Mode", info.mode || "—"],
    ["Key derivation", info.kdf || "—"],
    ["Modified", formatDateTime(info.modified)],
  ];

  const grid = h(
    "dl",
    { class: "info-grid" },
    ...rows.map(([label, value]) => h("div", { class: "info-row" }, h("dt", {}, label), h("dd", {}, value))),
  );

  const insecureMode =
    info.mode && (Number.parseInt(info.mode, 8) & 0o077) !== 0
      ? h(
          "p",
          { class: "form-error" },
          `This vault is accessible by other users (mode ${info.mode}). Run: chmod 600 ${info.vaultPath}`,
        )
      : null;

  const current = secureField({
    label: "Current master password",
    name: "current",
    autocomplete: "current-password",
    placeholder: "Current password",
    autofocus: true,
  });
  const next = secureField({
    label: "New master password",
    name: "next",
    autocomplete: "new-password",
    placeholder: "At least 8 characters",
  });
  const repeat = secureField({
    label: "Repeat new password",
    name: "repeat",
    autocomplete: "new-password",
    placeholder: "Same password again",
  });

  const errorBox = h("div", { class: "form-error", hidden: true });
  const submit = h(
    "button",
    { class: "btn primary", type: "button", onclick: () => form.requestSubmit() },
    "Change password",
  );

  const form = h(
    "form",
    { class: "settings-form", novalidate: true },
    current.field,
    next.field,
    repeat.field,
    errorBox,
  );

  form.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      form.requestSubmit();
    }
  });
  form.addEventListener("input", () => showError(errorBox, ""));

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    showError(errorBox, "");

    if (!current.input.value) {
      showError(errorBox, "Enter your current master password.");
      current.input.focus();
      return;
    }
    if ([...next.input.value].length < 8) {
      showError(errorBox, "Use at least 8 characters for the new master password.");
      next.input.focus();
      return;
    }
    if (next.input.value !== repeat.input.value) {
      showError(errorBox, "The new passwords do not match.");
      repeat.input.focus();
      return;
    }

    setBusy(submit, true, "Changing…");
    try {
      await invoke("change_master_password", {
        current: current.input.value,
        new: next.input.value,
      });
      state.info = await appInfo();
      if (state.modal) state.modal.close();
      toast("Master password changed. Backups made before now still use the old password.");
    } catch (error) {
      showError(errorBox, humanError(error));
      setBusy(submit, false);
      current.input.focus();
      current.input.select();
    }
  });

  const body = h(
    "div",
    {},
    grid,
    insecureMode,
    h(
      "section",
      { class: "settings-section" },
      h("h3", {}, "Change master password"),
      h(
        "p",
        {},
        "The vault is re-encrypted with a fresh salt and key. This does not rekey copies you made earlier.",
      ),
      form,
    ),
  );

  const lockNow = h(
    "button",
    { class: "btn ghost", type: "button", onclick: () => lockVault("Vault locked.") },
    icon("lock", 14),
    "Lock vault now",
  );

  const switchBtn = info.profilesEnabled
    ? h(
        "button",
        {
          class: "btn ghost",
          type: "button",
          onclick: switchAccount,
        },
        icon("user", 14),
        "Switch account",
      )
    : null;

  openModal({
    title: "Vault settings",
    subtitle: info.vaultName,
    body,
    actions: [switchBtn, lockNow, submit].filter(Boolean),
    width: 560,
  });
}

// ------------------------------------------------------------------ locking

// Activity only records a timestamp; a single timer checks it, so pointer and
// key events stay cheap. Timers are suspended while an Android app is in the
// background, so the deadline is also checked when the window becomes visible.
function resetIdle() {
  if (!state.info || !state.info.unlocked) return;
  state.lastActivity = Date.now();
  if (!state.idleTimer) scheduleIdleCheck(IDLE_MS);
}

function scheduleIdleCheck(delay) {
  clearTimeout(state.idleTimer);
  state.idleTimer = setTimeout(checkIdle, delay);
}

function checkIdle() {
  state.idleTimer = null;
  if (!state.info || !state.info.unlocked) return;
  const left = state.lastActivity + IDLE_MS - Date.now();
  if (left <= 0) lockVault("Vault locked after 5 minutes of inactivity.");
  else scheduleIdleCheck(left);
}

function stopIdle() {
  clearTimeout(state.idleTimer);
  state.idleTimer = null;
}

document.addEventListener("visibilitychange", () => {
  if (document.hidden) return;
  if (state.idleTimer) checkIdle();
  if (state.totpTick) state.totpTick();
});

async function lockVault(reason = "Vault locked.") {
  try {
    await invoke("lock_vault");
  } catch (error) {
    toast(humanError(error), "error");
    return;
  }

  stopTotp();
  stopIdle();
  if (state.modal) state.modal.close();
  state.entry = null;
  state.selected = null;
  state.entries = [];
  state.pane = "list";
  state.query = "";
  state.revealed = false;
  state.dirty = false;

  try {
    state.info = await appInfo();
  } catch {
    if (state.info) state.info.unlocked = false;
  }

  if (state.profilesEnabled) {
    try {
      state.accounts = await invoke("list_accounts");
    } catch {
      // Keep the current account list if the registry cannot be read.
    }
    const account =
      state.accounts.find((candidate) => candidate.id === state.accountId) || state.selectedAccount;
    if (account) {
      await selectAccount(account);
    } else {
      renderAccountPicker();
    }
  } else {
    renderUnlock();
  }
  toast(reason);
}

// ------------------------------------------------------------------ keyboard

function onKeydown(event) {
  if (state.modal) {
    if (event.key === "Escape") {
      event.preventDefault();
      state.modal.close();
    }
    return;
  }

  if (!state.info || !state.info.unlocked) return;

  const modifier = event.ctrlKey || event.metaKey;
  if (modifier && event.key.toLowerCase() === "k") {
    event.preventDefault();
    resetIdle();
    if (state.el && state.el.search) {
      state.el.search.focus();
      state.el.search.select();
    }
    return;
  }
  if (modifier && event.key.toLowerCase() === "n") {
    event.preventDefault();
    resetIdle();
    requestNewEntry();
    return;
  }
  if (modifier && event.key.toLowerCase() === "l") {
    event.preventDefault();
    lockVault("Vault locked.");
    return;
  }
  if (event.key === "Escape" && state.view === "edit") {
    event.preventDefault();
    cancelEditor();
  }
}

// --------------------------------------------------------------------- boot

(async function boot() {
  try {
    state.info = await appInfo(null);
  } catch (error) {
    renderFatal(error);
    return;
  }

  state.profilesEnabled = Boolean(state.info.profilesEnabled);
  state.accountId = state.info.accountId || null;

  document.addEventListener("keydown", onKeydown);
  for (const eventName of ["pointerdown", "keydown", "wheel", "touchmove"]) {
    document.addEventListener(eventName, resetIdle, { passive: true });
  }

  if (state.info.unlocked) {
    await enterVault();
    return;
  }

  if (!state.profilesEnabled) {
    renderUnlock();
    return;
  }

  try {
    state.accounts = await invoke("list_accounts");
  } catch (error) {
    renderFatal(error);
    return;
  }

  if (!state.accounts.length) {
    renderCreateAccount();
  } else if (state.accounts.length === 1) {
    await selectAccount(state.accounts[0]);
  } else {
    renderAccountPicker();
  }
})();
