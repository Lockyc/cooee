// The faces window's grid and size buttons, in a call with three other people.
const { test, expect } = require("@playwright/test");
const { openMeet, ipcCalls } = require("./harness");

const SIZES = [
  [360, 225],
  [560, 350],
  [800, 500],
];

async function facesWindow(page) {
  await openMeet(page, "three-others.html", { answers: { faces_sizes: SIZES } });
  await expect.poll(() => page.context().pages().find((p) => p.url().endsWith("#faces"))).toBeTruthy();
  const faces = page.context().pages().find((p) => p.url().endsWith("#faces"));
  await expect.poll(() => faces.locator(".tile").count()).toBe(3);
  return faces;
}

const columns = (faces) =>
  faces.evaluate(() => getComputedStyle(document.getElementById("grid")).gridTemplateColumns.split(" ").length);

test("three faces sit side by side in a wide window and 2×2 in a 16:10 one", async ({ page }) => {
  const faces = await facesWindow(page);
  await faces.setViewportSize({ width: 1000, height: 300 });
  await expect.poll(() => columns(faces)).toBe(3);
  await faces.setViewportSize({ width: 560, height: 350 });
  await expect.poll(() => columns(faces)).toBe(2);
  await faces.setViewportSize({ width: 300, height: 600 });
  await expect.poll(() => columns(faces)).toBe(1);
});

test("a size button asks for its size and the window's own size is marked", async ({ page }) => {
  const faces = await facesWindow(page);
  await faces.setViewportSize({ width: 560, height: 350 });
  const buttons = faces.locator("#sizes button");
  await expect(buttons).toHaveText(["Small", "Medium", "Large"]);
  await expect(faces.locator("#sizes button.current")).toHaveText("Medium");

  await buttons.nth(2).click();
  expect(await ipcCalls(page, "faces_size")).toEqual([{ index: 2 }]);
});
