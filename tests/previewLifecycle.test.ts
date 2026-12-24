import { mount, flushPromises } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { nextTick } from "vue";
import ArtifactPreview from "../src/components/ArtifactPreview.vue";

// Only the transport is mocked. The controller and display validator are real.
const workers = vi.hoisted(() => [] as Worker[]);
vi.mock("../src/preview/renderer.worker?worker&inline", () => ({
  default: class {
    terminate = vi.fn();
    postMessage = vi.fn();
    constructor() {
      workers.push(this as unknown as Worker);
    }
  },
}));
afterEach(() => {
  vi.useRealTimers();
  workers.length = 0;
});

it("discards mismatched, duplicate, late and superseded renderer output", async () => {
  const props = { format: "react" as const, source: "draft", revisionId: "r1" };
  const wrapper = mount(ArtifactPreview, { props });
  const view = wrapper.get(".surface").element.shadowRoot!;
  const reply = (worker: Worker, revision: string, word: string) =>
    worker.onmessage!(
      new MessageEvent("message", {
        data: { revision, step: 0, tree: JSON.stringify(["div", 0, [], [word]]) },
      }),
    );
  await flushPromises();
  const [first] = workers;
  expect(first.postMessage).toHaveBeenCalledWith({
    format: "react",
    step: 0,
    source: "draft",
    revision: "r1",
  });
  reply(first, "r2", "wrong");
  expect(view.textContent).toBe("");
  reply(first, "r1", "correct");
  reply(first, "r1", "duplicate");
  expect(view.querySelector("div")!.textContent).toBe("correct");
  await wrapper.setProps({ source: "changed" });
  await flushPromises();
  expect(first.terminate).toHaveBeenCalled();
  reply(first, "r1", "stale");
  expect(view.textContent).toBe("");
  await wrapper.get('[aria-label="Stop preview"]').trigger("click");
  expect(workers[1].terminate).toHaveBeenCalled();
  reply(workers[1], "r1", "late");
  expect(view.textContent).toBe("");
  await wrapper.get('[aria-label="Restart preview"]').trigger("click");
  await flushPromises();
  wrapper.unmount();
  expect(workers[2].terminate).toHaveBeenCalled();
});

it("tears down crashed and silent workers and keeps the local buffer editable", async () => {
  vi.useFakeTimers();
  const wrapper = mount(ArtifactPreview, {
    props: { format: "html", source: "<p>Keep me</p>", revisionId: "r1" },
  });
  await flushPromises();
  workers[0].onerror!(new ErrorEvent("error", { message: "private error" }));
  await nextTick();
  expect(workers[0].terminate).toHaveBeenCalled();
  expect(wrapper.text()).not.toContain("private error");
  expect(wrapper.get("pre").text()).toBe("<p>Keep me</p>");
  await wrapper.get('[aria-label="Restart preview"]').trigger("click");
  await flushPromises();
  vi.advanceTimersByTime(5001);
  await nextTick();
  expect(wrapper.text()).toContain("timed out");
  expect(workers[1].terminate).toHaveBeenCalled();
  await wrapper.get(".notice button").trigger("click");
  expect(wrapper.emitted("edit")).toHaveLength(1);
  wrapper.unmount();
});
