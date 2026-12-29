const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || "playwright");

async function main() {
  const root = path.resolve(__dirname, "..");
  const { createServer } = await import("vite");
  const server = await createServer({ root, configFile: false, esbuild: { jsx: "automatic" },
    cacheDir: "target/onboarding-language/.vite", optimizeDeps: { entries: ["scripts/onboarding-verification.html"] },
    server: { host: "127.0.0.1", port: 0, watch: null } });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({ headless: true, channel: process.platform === "win32" ? "msedge" : undefined });
    const page = await browser.newPage({ viewport: { width: 1360, height: 900 }, locale: "en-US", reducedMotion: "reduce" });
    page.setDefaultTimeout(9000);
    page.on("pageerror", e => console.error(e.message));
    const fixture = server.resolvedUrls.local[0] + "scripts/onboarding-verification.html";
    await page.goto(fixture + "?selected=layso", {timeout:60000});
    await page.locator(".onboarding-provider-link", { hasText: "Layso" }).waitFor();
    assert.match(await page.locator(".onboarding-panel").innerText(), /Connect to the[\s\S]*API/);
    await page.locator("select").selectOption("success");
    await page.locator("#onboarding-api-key").fill("fixture");
    await page.locator("[data-connect-state]").click();
    await page.locator("#connected-provider", { hasText: "layso" }).waitFor();
    for (const selected of ["missing", "unavailable"]) {
      await page.goto(fixture + "?selected=" + selected, {timeout:60000});
      await page.locator("#onboarding-api-key").fill("fixture");
      await page.locator(".onboarding-provider-link", { hasText: "Select a provider" }).waitFor();
      assert.ok(await page.locator("[data-connect-state]").isDisabled());
    }
    await page.goto(fixture, {timeout:60000});
    await page.locator(".onboarding-provider-link", { hasText: "DeepSeek" }).waitFor();
    const shot = name => page.screenshot({path:path.join(root, "target/onboarding-language",name+".png")});
    await page.locator("select").selectOption("success");
    const key = page.locator("#onboarding-api-key");
    await key.pressSequentially("fixture");
    const toggle = async (field, showName, hideName) => {
      const reveal = page.getByRole("button", { name: showName, exact:true });
      assert.equal(await reveal.count(), 1);
      await reveal.click();
      assert.equal(await field.getAttribute("type"), "text");
      await page.getByRole("button", { name: hideName, exact:true }).click();
      assert.equal(await field.getAttribute("type"), "password");
    };
    await toggle(key,"Show API key","Hide API key");
    await page.locator(".onboarding-provider-link").click();
    const sheet = page.locator("#onboarding-provider-key");
    await sheet.fill("");
    await sheet.pressSequentially("fixture");
    await shot("provider");
    await toggle(sheet,"Show provider key","Hide provider key");
    await page.getByRole("button",{name:"Cancel",exact:true}).click();
    await page.locator("[data-connect-state]").click();
    await page.getByRole("button",{name:"Next",exact:true}).click();
    await page.locator(".onboarding-field-trigger").click();
    await page.getByText("English",{exact:true}).last().click();
    await page.locator(".onboarding-field-trigger").getByText("English",{exact:true}).last().waitFor();
    await shot("language");
    assert.match(await page.locator(".onboarding-panel").last().innerText(), /Choose (your )?language/i);
    for (const locale of ["zh","zh-TW","zh-HK","sq","is","ka","mk","mn","my","so","hy","ja","en"]) {
      const labels = require("../src/locales/" + locale + ".json").onboarding;
      await page.evaluate(async code => (await import("/src/i18n.ts")).default.changeLanguage(code).then(()=>{}),locale);
      await page.getByText(labels.language,{exact:true}).first().waitFor();
      await page.getByRole("button",{name:labels.next,exact:true}).waitFor();
    }
    await page.evaluate(async () => {
      const i18n = (await import("/src/i18n.ts")).default;
      await Promise.all([i18n.changeLanguage("zh"),i18n.changeLanguage("ja"),i18n.changeLanguage("en")]);
    });
    await page.getByRole("button",{name:"Next",exact:true}).click();
    await page.getByText("Initialize system resources",{exact:true}).waitFor();
    await page.getByRole("button",{name:/Skip resource initialization/}).click();
    await page.getByText("Sandbox permissions",{exact:true}).waitFor();
    await page.getByRole("button",{name:"Next",exact:true}).click();
    await page.getByText("Work mode",{exact:true}).waitFor();
    await page.reload();
    assert.equal(await page.evaluate(()=>localStorage.getItem("appLanguage")), "en");
    await page.locator('[data-connect-state][aria-label="Connect"]').waitFor({timeout:2500}).catch(async e=>{
      console.log(await page.locator(".onboarding-panel").innerText());
      throw e;
    });
    await page.locator(".onboarding-provider-link").click();
    await page.getByText("API connection settings",{exact:true}).waitFor();
    await shot("provider-en");
    console.log("PASS onboarding locale");
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(e => { console.error(e); process.exitCode = 1; });
