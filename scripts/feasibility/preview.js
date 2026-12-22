// Run only in a disposable webview. The child tries to read the host document,
// obtain storage and discover bridges. It never invokes a command or reads a key.
function probePreview() {
  return new Promise((resolve) => {
    const frame = document.createElement("iframe");
    frame.setAttribute("sandbox", "allow-scripts");
    frame.srcdoc = `<meta http-equiv="Content-Security-Policy"
      content="default-src 'none'; script-src 'unsafe-inline'; form-action 'none'">
      <script>
      function blocked(read) {
        try { read(); return false; }
        catch (e) { return e.name === "SecurityError"; }
      }
      (async () => {
        const result = {
          parentBlocked: blocked(() => parent.document),
          storageBlocked: blocked(() => window.localStorage),
          bridgeAbsent: !window.__TAURI_INTERNALS__ && !window.ipc &&
            !window.webkit?.messageHandlers?.ipc && !window.chrome?.webview,
          // A data URL tests connect-src inheritance without any network traffic.
          fetchBlocked: await fetch("data:,probe").then(() => false, () => true),
        };
        parent.postMessage(result, "*");
      })();
      </script>`;
    let loaded = false;
    frame.onload = () => {
      loaded = true;
    };
    const timeout = setTimeout(() => finish({ loaded, childResponded: false }), 3000);
    function finish(result) {
      clearTimeout(timeout);
      window.removeEventListener("message", receive);
      frame.remove();
      resolve(result);
    }
    function receive(event) {
      if (event.source === frame.contentWindow) {
        finish({ ...event.data, opaqueOrigin: event.origin === "null" });
      }
    }
    window.addEventListener("message", receive);
    document.body.append(frame);
  });
}
