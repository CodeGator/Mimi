// Docs: docs/autofill.md. Answers the in-page Mimi button (content.js): asks the running Mimi for a login
// for the origin of the tab that sent the request, and hands back what Mimi answers. Mimi asks the user
// to confirm in its own window, and only then answers.
//
// The origin is taken from the tab here, never from the message, so a page cannot ask for another
// site's login. Only the top frame of a tab is served. The pairing secret stays in this worker.

const ask = (message) =>
  new Promise((resolve) =>
    chrome.runtime.sendNativeMessage("com.codegator.mimi", message, (answer) =>
      resolve(chrome.runtime.lastError ? null : answer),
    ),
  );

async function find(tab) {
  const { secret } = await chrome.storage.local.get("secret");
  if (!secret) return { status: "unpaired" };
  let origin;
  try {
    origin = new URL(tab.url).origin;
  } catch {
    return { status: "unsupported" };
  }
  const answer = await ask({ v: 1, id: String(Date.now()), type: "find", origin, secret });
  if (!answer) return { status: "helper_missing" };
  if (answer.status === "not_paired") {
    await chrome.storage.local.remove("secret");
    return { status: "unpaired" };
  }
  if (answer.status !== "ok") return { status: answer.status };
  return { status: "ok", origin, username: answer.username, password: answer.password };
}

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (sender.id !== chrome.runtime.id || !sender.tab || sender.frameId !== 0) return;
  if (!message || message.type !== "fill") return;
  find(sender.tab).then(sendResponse, () => sendResponse({ status: "error" }));
  return true; // the answer comes later
});
