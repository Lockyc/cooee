// share.js against a share that arrives over a peer connection: what its stats line reports.
const { test, expect } = require("@playwright/test");
const { openMeet, ipcCalls } = require("./harness");

test("a shown share logs the frame size the network delivers beside the share window's and Meet's", async ({ page }) => {
  await openMeet(page, "remote-share.html");
  await expect
    .poll(async () => (await ipcCalls(page, "share_stats")).length, { timeout: 10000 })
    .toBeGreaterThan(0);

  const stats = JSON.parse((await ipcCalls(page, "share_stats")).at(-1).json);
  expect(stats.received.frame).toEqual([320, 180]);
  expect(stats.popup.video).toEqual([320, 180]);
  expect(stats.meet.tiles).toEqual([{ box: [640, 360], video: [320, 180], shown: true }]);
  expect(stats.meet.visibility).toBe("visible");
});
