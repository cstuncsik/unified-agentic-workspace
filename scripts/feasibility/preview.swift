// Run the same child in a temporary, bridge-free macOS WKWebView. This is a
// control for the WebKit sandbox, not a test of Tauri command authorization.
import WebKit

final class Probe: NSObject, WKNavigationDelegate {
    let source = try! String(contentsOfFile: CommandLine.arguments[1], encoding: .utf8)

    func webView(_ view: WKWebView, didFinish navigation: WKNavigation!) {
        view.callAsyncJavaScript(source + "\nreturn await probePreview();", arguments: [:],
                                 in: nil, in: .page) { result in
            guard case .success(let value) = result, let checks = value as? [String: Bool] else {
                print(result)
                exit(1)
            }
            print(checks)
            exit(checks.count == 5 && checks.values.allSatisfy { $0 } ? 0 : 1)
        }
    }
}

let config = WKWebViewConfiguration()
config.websiteDataStore = .nonPersistent()
let probe = Probe()
let view = WKWebView(frame: .zero, configuration: config)
view.navigationDelegate = probe
view.loadHTMLString("<!doctype html><body></body>", baseURL: URL(string: "https://fixture.invalid"))
DispatchQueue.main.asyncAfter(deadline: .now() + 20) { exit(1) }
RunLoop.main.run()
