// Docs: docs/autofill.md. Puts a small Mimi button inside a login field (a password field, or the user
// name field before it) while that field has focus. Clicking it asks Mimi, through background.js, for the
// login for this page; Mimi asks you to confirm in its own window, and only then is anything filled.
//
// The script only looks at the page's fields to find login forms. It reads no values, sends nothing
// by itself, and nothing is asked of Mimi until the button is clicked by the user. The button lives in a
// closed shadow root, and only real (trusted) clicks count. Top frame only.

(() => {
  const SIZE = 22;
  const MESSAGES = {
    locked: "Mimi is locked. Unlock it, then try again.",
    declined: "Not filled: you said no, or Mimi was not answered in time.",
    busy: "Mimi is already asking about another request.",
    no_match: "Mimi has no login for this site.",
    unpaired: "This browser is not paired with Mimi. Use the Mimi button in the toolbar to pair it.",
    unavailable: "Mimi is not running with autofill on.",
    helper_missing: "Mimi's helper is not available.",
    unsupported: "This page cannot be filled.",
  };

  const visible = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && !el.disabled && !el.readOnly;
  };
  const isInput = (el) => el instanceof HTMLInputElement;
  const isPassword = (el) => isInput(el) && el.type === "password";
  const isText = (el) => isInput(el) && ["text", "email", "tel", ""].includes((el.getAttribute("type") || "").toLowerCase());
  const scopeOf = (el) => el.form || document;
  const follows = (a, b) => Boolean(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);

  // The visible text field that comes just before a password field.
  const userBefore = (pw) =>
    [...scopeOf(pw).querySelectorAll("input")].filter((el) => isText(el) && visible(el) && follows(el, pw)).pop() || null;

  // A field that is plainly for a user name or an email address, for sites that ask for it on a page
  // of its own and for the password on the next (the page has no password field yet).
  const looksLikeUserName = (el) => {
    if (el.type === "email") return true;
    if (/\b(username|email)\b/i.test(el.autocomplete || "")) return true;
    return /user|login|e-?mail|account/i.test(`${el.name} ${el.id}`) && !/search|first|last|nick|display/i.test(`${el.name} ${el.id}`);
  };

  // The login a focused field belongs to ({ pw, user }), or null if it is not a login field.
  // `pw` is null on a page that asks for the user name alone.
  function loginFor(el) {
    if (!isInput(el) || !visible(el)) return null;
    if (isPassword(el)) return { pw: el, user: userBefore(el) };
    if (!isText(el) && el.type !== "email") return null;
    const pw = [...scopeOf(el).querySelectorAll("input[type=password]")].find((p) => visible(p) && follows(el, p));
    if (pw) return userBefore(pw) === el ? { pw, user: el } : null;
    const anyPassword = [...document.querySelectorAll("input[type=password]")].some(visible);
    return !anyPassword && looksLikeUserName(el) ? { pw: null, user: el } : null;
  }

  // Sites built on frameworks watch the value through its setter and the events, so use both.
  function setValue(el, value) {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }

  // --- the button -----------------------------------------------------------------------------------

  const host = document.createElement("div");
  host.style.cssText = "all: initial; position: fixed; z-index: 2147483647; display: none;";
  const root = host.attachShadow({ mode: "closed" });
  root.innerHTML = `
    <style>
      button { all: initial; box-sizing: border-box; width: ${SIZE}px; height: ${SIZE}px; border-radius: 50%;
        background: #b3261e; cursor: pointer; display: flex; align-items: center; justify-content: center; }
      button:hover { background: #d03b32; }
      svg { width: 14px; height: 14px; }
      #tip { position: absolute; top: ${SIZE + 4}px; right: 0; width: max-content; max-width: 240px; padding: 6px 8px;
        border-radius: 6px; background: #222; color: #fff; font: 12px/1.3 system-ui, sans-serif; display: none; }
    </style>
    <button type="button" title="Fill from Mimi" aria-label="Fill from Mimi">
      <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="6" r="2.4" fill="#fff"/><path d="M6.8 7.5h2.4L10 13H6z" fill="#fff"/></svg>
    </button>
    <div id="tip" role="status"></div>`;
  const button = root.querySelector("button");
  const tip = root.getElementById("tip");

  let current = null; // { el, login } for the field the button sits in
  let busy = false;
  let tipTimer = 0;

  function say(text) {
    clearTimeout(tipTimer);
    tip.textContent = text;
    tip.style.display = text ? "block" : "none";
    if (text) tipTimer = setTimeout(() => say(""), 5000);
  }

  function hide() {
    current = null;
    host.style.display = "none";
    say("");
  }

  // Places the button inside the right end of the field, stepping left if something (such as a
  // show-password eye) is in the way.
  function place() {
    if (!current) return;
    const { el } = current;
    if (!el.isConnected || !visible(el)) return hide();
    const r = el.getBoundingClientRect();
    if (r.width < 90 || r.bottom < 0 || r.top > innerHeight) return hide();
    const top = r.top + (r.height - SIZE) / 2;
    host.style.display = "none"; // so the page element under it can be seen
    let left = r.right - SIZE - 6;
    for (let i = 0; i < 4; i++, left -= SIZE + 4) {
      const hit = document.elementFromPoint(left + SIZE / 2, top + SIZE / 2);
      if (hit === el || !hit) break;
    }
    host.style.left = `${Math.max(r.left, left)}px`;
    host.style.top = `${top}px`;
    host.style.display = "block";
  }

  let frame = 0;
  const placeSoon = () => {
    if (!current || frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      place();
    });
  };

  document.addEventListener("focusin", (e) => {
    const el = e.target;
    const login = loginFor(el);
    if (!login) return hide();
    if (current && current.el !== el) say("");
    current = { el, login };
    place();
  });
  document.addEventListener("focusout", (e) => {
    // While Mimi is being asked, its window takes focus from the page; keep the answer's target.
    if (!busy && current && e.target === current.el) hide();
  });
  addEventListener("scroll", placeSoon, true);
  addEventListener("resize", placeSoon);

  // Keep the click from taking focus away from the field (which would hide the button first).
  button.addEventListener("mousedown", (e) => e.preventDefault());
  button.addEventListener("click", async (e) => {
    e.preventDefault();
    e.stopPropagation();
    if (!e.isTrusted || busy || !current) return;
    const target = current.el;
    busy = true;
    say("Waiting for you to confirm in Mimi.");
    let answer = null;
    try {
      answer = await chrome.runtime.sendMessage({ type: "fill" });
    } catch {
      // The extension was reloaded or removed while this page was open.
    }
    busy = false;
    if (!answer || answer.status !== "ok") {
      return say(MESSAGES[answer && answer.status] || "Mimi could not answer for this page.");
    }
    // The page may have moved on while Mimi was being answered.
    const login = location.origin === answer.origin ? loginFor(target) : null;
    if (!login) return say("The page changed; nothing was filled.");
    if (login.user) setValue(login.user, answer.username);
    if (login.pw) setValue(login.pw, answer.password);
    say(
      !login.pw
        ? "Filled the user name."
        : login.user
          ? "Filled."
          : "Filled the password; found no username field.",
    );
  });

  document.documentElement.append(host);
})();
