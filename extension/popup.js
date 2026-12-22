// Prototype (step 1 of docs/autofill.md): asks the running Mimi to answer a ping. Sends and fills nothing.
const out = document.getElementById("out");
chrome.runtime.sendNativeMessage(
  "com.codegator.mimi",
  { v: 1, id: String(Date.now()), type: "ping" },
  (answer) => {
    if (chrome.runtime.lastError) {
      out.textContent = "Mimi's helper is not registered: " + chrome.runtime.lastError.message;
    } else if (answer && answer.status === "ok") {
      out.textContent = "Connected to Mimi " + answer.mimi + ".";
    } else if (answer && answer.status === "unavailable") {
      out.textContent = "Mimi is not running with autofill on.";
    } else {
      out.textContent = "Unexpected answer from Mimi.";
    }
  },
);
