import { expect, it } from "vitest";
import { displayTree } from "../src/preview/display";
import { maxSource } from "../src/preview/protocol";
import { markup } from "../src/preview/markup";
import { sandbox } from "../src/preview/sandbox";

it("runs local React and isolates it from host objects", async () => {
  const app = await sandbox(
    "react",
    `
    import React, {useState} from 'react'
    export default function App(){
      const [n,set]=useState(2)
      return <button onClick={()=>set(n+1)}>{n} {typeof fetch} {typeof window.parent}</button>
    }
  `,
  );
  expect(displayTree(app.render()).root.textContent).toBe("2 undefined undefined");
  expect(app.click(1)).toContain('"3"');
  app.dispose();
});
it("runs inline local HTML in a private document", async () => {
  const page = await sandbox("html", '<button onclick="this.textContent=42">go</button>');
  expect(page.render()).toContain("go");
  expect(page.click(1)).toContain("42");
  page.dispose();
});

it("renders a local Mermaid flowchart", async () => {
  const page = await sandbox("mermaid", "flowchart LR\nA[Draft] --> B[Review] --> C[Saved]");
  const result = page.render();
  expect(result).toContain("Saved");
  expect(result).toContain("rect");
  page.dispose();
});

it("constructs inert nodes even when guest output is forged", () => {
  const forged = JSON.stringify([
    "body",
    0,
    [],
    [
      ["style", 1, [], ["body{color:red}"]],
      ["script", 2, [], ["untrusted()"]],
      ["img", 3, [["src", "data:,probe"]], []],
      [
        "a",
        4,
        [
          ["href", "file:///probe"],
          ["id", "app"],
        ],
        ["text"],
      ],
      [
        "button",
        5,
        [
          ["onclick", "untrusted()"],
          ["formaction", "ipc://probe"],
          ["style", "background:image-set('probe');color:#123;position:fixed"],
        ],
        ["OK"],
      ],
      [
        "svg",
        6,
        [["onload", "untrusted()"]],
        [
          ["foreignObject", 7, [], []],
          ["use", 8, [["href", "#app"]], []],
          [
            "rect",
            9,
            [
              ["width", "9999999999999999"],
              ["stroke-dasharray", "0.001"],
              ["fill", "url(probe)"],
            ],
            [],
          ],
        ],
      ],
    ],
  ]);
  const { root } = displayTree(forged);
  expect(root.querySelector("button")?.style.color).toBe("rgb(17, 34, 51)");
  expect(root.textContent).toBe("textOK");
  expect(root.querySelector("rect")?.attributes.length).toBe(0);
  expect(
    root.querySelector(
      "script,style,img,a,use,foreignObject,[onload],[src],[href],[onclick],[formaction],[id],[style*=image],[style*=fixed]",
    ),
  ).toBeNull();
  expect(() => displayTree(JSON.stringify(["body", 0, [], Array(3001).fill("x")]))).toThrow();
  expect(() => displayTree(JSON.stringify(["button", {}, [], []]))).toThrow();
});

it("keeps SVG inert, rejects malformed XML and respects source limits before running", async () => {
  const doc = markup(
    "svg",
    '<svg><script>throw Error()</script><circle cx="3" cy="6" r="2" onload="x()"/></svg>',
  );
  const { root } = displayTree(doc);
  expect(root.querySelector("circle")?.getAttribute("cx")).toBe("3");
  expect(root.querySelector("script,[onload]")).toBeNull();
  expect(() => markup("svg", "<svg><path></svg>")).toThrow();
  await expect(sandbox("mermaid", "not a diagram")).rejects.toBe("diagram");
  await expect(sandbox("react", " ".repeat(maxSource + 1))).rejects.toBe("size");
});

it.each([
  ["react", 'import plot from "recharts"; export default () => <div/>', "import"],
  ["html", '<script src="file:///missing"></script>', "import"],
  ["html", '<script>throw Error("private input")</script>', "runtime"],
  ["react", "export default function Broken() { return <", "syntax"],
] as const)("reports only a controlled error category in %s", async (format, source, error) => {
  let page: Awaited<ReturnType<typeof sandbox>> | undefined;
  try {
    await expect(
      (async () => {
        page = await sandbox(format, source);
        return page.render();
      })(),
    ).rejects.toBe(error);
  } finally {
    page?.dispose();
  }
});

it("displays static Markdown and code without script evaluation, links or resources", () => {
  const { root } = displayTree(
    markup(
      "markdown",
      "# Hello\n\n[link](https://example.test)\n\n![secret](file:///missing)\n\n<script>hidden</script>\n\n---",
    ),
  );
  expect(root.querySelector("h1")?.textContent).toBe("Hello");
  expect(root.querySelector("script,a,img")).toBeNull();
  expect(root.textContent).toContain("<script>");
  expect(displayTree(markup("code", "const text = '<img>'")).root.textContent).toBe(
    "const text = '<img>'",
  );
});
