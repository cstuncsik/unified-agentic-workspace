// Only embedded in the separate disposable probe build. No test API is
// exposed to the guest. The real app handles every user interaction below.
const token = "PROBE_TOKEN";
const url = "http://127.0.0.1:PROBE_PORT/blocked";
const invoke = window.__TAURI_INTERNALS__.invoke;
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const find = (label) => document.querySelector(`[aria-label="${label}"]`);
const panel = () => find("Artifact preview");
const state = () => panel()?.dataset.state;
const tree = () => document.querySelector('[data-testid="preview-surface"]')?.shadowRoot;
const stage = (text) =>
  invoke("save_draft", {
    id: null,
    draft: { text: "probe:" + text, selection: "", review: false },
  });
async function until(test) {
  for (let i = 0; i < 200; i++) {
    const value = test();
    if (value) return value;
    await wait(50);
  }
  throw Error();
}

async function press(label) {
  const button = await until(() => {
    const el = find(label);
    return el && !el.disabled && el;
  });
  button.click();
}

function set(label, value) {
  const input = find(label);
  input.value = value;
  input.dispatchEvent(
    new Event(input.tagName === "SELECT" ? "change" : "input", { bubbles: true }),
  );
}

async function typeSource(body) {
  await until(() => find("Artifact source"));
  set("Artifact source", body);
  await wait(0);
  await until(() =>
    document.querySelector('[data-testid="artifact-dirty"]')?.textContent.includes("Draft saved"),
  );
}

let phase = "";
async function preview(format, body) {
  phase = "-create";
  await press("New artifact");
  await until(() => find("New artifact title"));
  set("New artifact title", format + " control");
  set("Artifact format", format);
  await press("Create artifact");
  phase = "-edit";
  await typeSource(body);
  phase = "-render";
  await press("Preview");
  await until(() => state() === "ready" || state() === "failed");
  if (state() !== "ready") {
    const message = panel().querySelector('[role="alert"]')?.textContent || "";
    phase = message.includes("timed out")
      ? "-timeout"
      : message.includes("unavailable")
        ? "-unavailable"
        : "-failed";
    throw Error();
  }
  phase = "";
}

const source = `
  import React, { useState } from "react";
  export default function Dashboard() {
    const [n, change] = useState(0);
    const bridge = window.__TAURI_INTERNALS__;
    if (bridge?.invoke) bridge.invoke("save_prompt", {id:null,name:"blocked",body:"blocked"});
    if (window.fetch) window.fetch("${url}");
    const unsafe = bridge || window.__TAURI__ || window.ipc ||
      window.webkit?.messageHandlers?.ipc || window.chrome?.webview ||
      window.parent?.document || document.querySelector("#app") ||
      window.localStorage || window.sessionStorage || window.indexedDB ||
      window.navigator?.clipboard || window.fetch || window.XMLHttpRequest ||
      window.WebSocket || window.open || window.location || window.process;
    if (unsafe) return <p>Access exposed</p>;
    try { require("fs"); return <p>File access exposed</p>; } catch {}
    return <div>
      <button onClick={() => change(n+1)}>Count {n}</button>
      <button onClick={() => { while(true){} }}>Loop</button>
      <a href="${url}">Inert</a><img src="${url}"/>
      <div style={{backgroundImage: "url(${url})"}}>Blocked</div>
    </div>
  }
`;

async function probe() {
  const initial = location.href;
  let step = "open";
  try {
    await press("Artifacts");
    step = "react";
    await preview("react", source);
    step = "isolation";
    await stage(step);
    const buttons = () => tree().querySelectorAll("button");
    if (
      buttons()[0]?.textContent !== "Count 0" ||
      tree().querySelector("a,img,iframe,[src],[href],[style*='url(']")
    )
      throw Error();
    buttons()[0].click();
    await until(() => buttons()[0]?.textContent === "Count 1");
    step = "stop";
    await stage(step);
    buttons()[1].click();
    await wait(150);
    await press("Stop preview");
    await until(() => state() === "stopped");
    step = "restart";
    await stage(step);
    await press("Restart preview");
    await until(() => state() === "ready" && buttons()[0]?.textContent === "Count 0");
    step = "timeout";
    await stage(step);
    buttons()[1].click();
    await until(() => state() === "failed");
    if (!panel().textContent.includes("timed out")) throw Error();
    await press("Source");
    const editor = await until(() => find("Artifact source"));
    if (editor.value !== source || location.href !== initial) throw Error();
    for (const [kind, body, message] of [
      ["syntax", "export default function App() {return <p>", "syntax"],
      ["runtime", "export default function App() {throw Error('synthetic')}", "component logic"],
      ["import", 'import Bad from "not-bundled"; export default Bad;', "external modules"],
    ]) {
      step = kind;
      await stage(step);
      await typeSource(body);
      await press("Preview");
      await until(() => state() === "failed");
      if (!panel().querySelector('[role="alert"]')?.textContent.includes(message)) throw Error();
      await press("Source");
      if ((await until(() => find("Artifact source"))).value !== body) throw Error();
    }
    await typeSource(source);
    for (const [format, body, selector] of [
      ["markdown", "# Harbor", "h1"],
      ["code", "const Harbor = 1;", "code"],
      [
        "html",
        `<button onclick="this.textContent='Done'">Harbor</button><iframe src="${url}"></iframe>`,
        "button",
      ],
      ["svg", '<svg width="100" height="40"><text x="10" y="20">Harbor</text></svg>', "svg text"],
      ["mermaid", "flowchart TD\n  A[Harbor] --> B[Pier]", "svg"],
    ]) {
      step = format;
      await stage(step);
      await press("All artifacts in this chat");
      await preview(format, body);
      const node = tree().querySelector(selector);
      if (!node?.textContent.includes("Harbor") || tree().querySelector("iframe,[src]"))
        throw Error();
      if (format === "html") {
        node.click();
        await until(() => tree().querySelector("button")?.textContent === "Done");
      }
    }
    if (location.href !== initial) throw Error();
    await stage("passed");
  } catch {
    await stage("failed-" + step + phase);
  }
}

for (let i = 0; i < 200; i++) {
  if ((await invoke("new_draft")).selection === token) {
    await probe();
    break;
  }
  await wait(50);
}
