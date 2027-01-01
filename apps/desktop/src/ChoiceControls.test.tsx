// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { SelectField } from "./ChoiceControls";

let host: HTMLDivElement, root: Root, field: HTMLButtonElement;
const change = vi.fn(), dismiss = vi.fn();
beforeEach(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  await act(async () => root.render(<div onKeyDown={dismiss}>
    <label>目录<SelectField value="a" onChange={change}>
      <option value="a">Alpha</option>
      <option value="b" disabled>Beta</option>
      <option value="c">Charlie</option>
    </SelectField></label>
  </div>));
  field = host.querySelector<HTMLButtonElement>('[role=combobox]')!;
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});
const key = (key: string) => act(async () => {
  field.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
});
const active = () => document.getElementById(field.getAttribute("aria-activedescendant")!)?.dataset.value;
it("closes on a second click even when WebKit would blur the trigger on mouse down", async () => {
  await act(async () => field.click());
  await key("End");
  expect(active()).toBe("c");
  await act(async () => {
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    if (field.dispatchEvent(down)) field.blur();
  });
  await act(async () => field.click());
  expect(field.getAttribute("aria-expanded")).toBe("false");
  expect(host.querySelector('[role=listbox]')).toBeNull();
  expect(change).not.toHaveBeenCalled();
});
it("previews enabled options without changing the checkmark until Enter", async () => {
  await act(async () => field.click());
  expect(active()).toBe("a");
  await key("ArrowDown");
  expect(active()).toBe("c");
  expect(host.querySelector('[aria-selected=true]')?.getAttribute("data-value")).toBe("a");
  await key("ArrowDown");
  expect(active()).toBe("a");
  await key("ArrowUp");
  expect(active()).toBe("c");
  expect(change).not.toHaveBeenCalled();
  await key("Enter");
  expect(change).toHaveBeenCalledExactlyOnceWith("c");
  expect(document.activeElement).toBe(field);
  expect(field.getAttribute("aria-expanded")).toBe("false");
});
it("dismisses on Escape, Tab and outside pointer press without submitting or closing the parent", async () => {
  await key("Enter");
  await key("End");
  await key("Escape");
  expect(dismiss).not.toHaveBeenCalled();
  expect(active()).toBeUndefined();
  await key("ArrowDown");
  await key("Tab");
  expect(active()).toBeUndefined();
  await key("c");
  expect(active()).toBe("c");
  await act(async () => { document.body.dispatchEvent(new Event("pointerdown", { bubbles: true })); });
  expect(active()).toBeUndefined();
  expect(change).not.toHaveBeenCalled();
});
