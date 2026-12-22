// Docs: docs/autofill.md. A click on the button asks the running Mimi for a login for this page's
// origin. Mimi asks you to confirm in its own window, and only then answers; the page's login form
// is filled with what it gives.
//
// Nothing happens until the button is clicked: there is no content script and no access to pages.
// `activeTab` gives access to the one tab, for this click only. The browser is paired with Mimi once,
// by a code that Mimi shows; the secret Mimi gives back is kept in this extension's storage.

const out = document.getElementById("out");
const say = (text) => (out.textContent = text);
const show = (paired) => {
  document.getElementById("fillbox").hidden = !paired;
  document.getElementById("pairbox").hidden = paired;
};

// Runs inside the page. Fills the first visible password field, and the visible text field before it.
// Returns what it did, never the values.
function fillForm(expectedOrigin, username, password) {
  // The page may have moved on since the click.
  if (location.origin !== expectedOrigin) return "moved";
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && !el.disabled && !el.readOnly;
  };
  const pw = [...document.querySelectorAll("input[type=password]")].find(visible);
  if (!pw) return "no-form";
  const scope = pw.form || document;
  const fields = [...scope.querySelectorAll("input")].filter(
    (el) => visible(el) && ["text", "email", "tel", ""].includes((el.getAttribute("type") || "").toLowerCase()),
  );
  const user = fields.filter((el) => el.compareDocumentPosition(pw) & Node.DOCUMENT_POSITION_FOLLOWING).pop();
  // Sites built on frameworks watch the value through its setter and the events, so use both.
  const set = (el, value) => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    setter.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  if (user) set(user, username);
  set(pw, password);
  return user ? "filled" : "filled-password-only";
}

function ask(message) {
  return new Promise((resolve) =>
    chrome.runtime.sendNativeMessage("com.codegator.mimi", message, (answer) =>
      resolve(chrome.runtime.lastError ? null : answer),
    ),
  );
}

// What this browser calls itself, to name it in Mimi's list of paired browsers.
const browserName = () => (navigator.userAgent.includes("Edg/") ? "Edge" : "Chrome");

const getSecret = async () => (await chrome.storage.local.get("secret")).secret || null;

async function start() {
  const paired = Boolean(await getSecret());
  show(paired);
  say(paired ? "Mimi asks you to confirm in its own window." : "This browser is not paired with Mimi yet.");
}

document.getElementById("pair").addEventListener("click", async () => {
  const code = document.getElementById("code").value.trim();
  if (!/^[0-9]{6}$/.test(code)) return say("The code is six digits.");
  const answer = await ask({ v: 1, id: String(Date.now()), type: "pair", code, name: browserName() });
  if (!answer) return say("Mimi's helper is not available.");
  if (answer.status === "unavailable") return say("Mimi is not running with autofill on.");
  if (answer.status === "pairing_closed") return say("Mimi is not waiting for a code. Choose Pair a browser in Mimi, then try again.");
  if (answer.status === "wrong_code") return say("That is not the code Mimi shows.");
  if (answer.status !== "ok" || !answer.secret) return say("Mimi could not pair.");
  await chrome.storage.local.set({ secret: answer.secret });
  await start();
  say("Paired. Open a login page and click Fill.");
});

document.getElementById("fill").addEventListener("click", async () => {
  const secret = await getSecret();
  if (!secret) return start();
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  let origin;
  try {
    origin = new URL(tab.url).origin;
  } catch {
    return say("This page cannot be filled.");
  }
  const answer = await ask({ v: 1, id: String(Date.now()), type: "find", origin, secret });
  if (!answer) return say("Mimi's helper is not available.");
  if (answer.status === "unavailable") return say("Mimi is not running with autofill on.");
  if (answer.status === "not_paired") {
    await chrome.storage.local.remove("secret");
    await start();
    return say("Mimi no longer knows this browser. Pair it again.");
  }
  if (answer.status === "locked") return say("Mimi is locked. Unlock it, then try again.");
  if (answer.status === "declined") return say("Not filled: you said no, or Mimi was not answered in time.");
  if (answer.status === "busy") return say("Mimi is already asking about another request.");
  if (answer.status === "no_match") return say("Mimi has no login for this exact site.");
  if (answer.status !== "ok") return say("Mimi could not answer for this page.");
  const [result] = await chrome.scripting.executeScript({
    target: { tabId: tab.id },
    func: fillForm,
    args: [origin, answer.username, answer.password],
  });
  const what = result && result.result;
  say(
    {
      filled: "Filled.",
      "filled-password-only": "Filled the password; found no username field.",
      "no-form": "No login form on this page.",
      moved: "The page changed; nothing was filled.",
    }[what] || "Nothing was filled.",
  );
});

start();
