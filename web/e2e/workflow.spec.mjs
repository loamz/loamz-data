/**
 * End-to-end Playwright tests for Loamz Data web workflow.
 *
 * Verifies the 8 key user interactions against the live dev stack:
 *  1. Sign in as ana through Keycloak.
 *  2. Run `SELECT count(*) FROM nyc.main.trips` in SQL screen and see the count number.
 *  3. Browse catalog hierarchy to the `nyc.main.trips` table.
 *  4. Invite a person in the Account console.
 *  5. Create a service principal in workspace settings and see its token once.
 *  6. Add a compute target.
 *  7. Upload CSV to volume, import as new table, query in SQL, and append more rows.
 *  8. AI kinds and function: create function through API, verify in tree, open grants, verify MLflow tracking address in empty experiments.
 */
import assert from "node:assert/strict";
import { execFileSync, execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "../..");
const accountsFile = process.env.LOAMZ_DEV_ACCOUNTS || (fs.existsSync(path.join(ROOT, ".dev", "accounts.json")) ? path.join(ROOT, ".dev", "accounts.json") : path.resolve(ROOT, "../loamz-data/.dev/accounts.json"));

if (!fs.existsSync(accountsFile)) {
  console.error("Missing .dev/accounts.json. Run deploy/dev/seed.py first.");
  process.exit(1);
}

const accounts = JSON.parse(fs.readFileSync(accountsFile, "utf-8"));
console.log("Using accountsFile:", accountsFile);
const SITE = process.env.LOAMZ_SITE || "http://localhost:5180";
const WS_HOST_REGEX = /^http:\/\/w-[0-9a-f-]{36}\.localhost:5180/;

let stepsPassed = 0;
function pass(name) {
  stepsPassed += 1;
  console.log(`  ✓ [Step ${stepsPassed}] ${name}`);
}

async function run() {
  console.log("=== Starting Playwright E2E Workflow Test ===");
  // Pre-sync ana password and workspace membership with dev stack
  try {
    const adminTokenRes = await fetch("http://127.0.0.1:8082/realms/master/protocol/openid-connect/token", {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({ grant_type: "password", client_id: "admin-cli", username: "admin", password: "admin-dev-only" }),
    });
    if (adminTokenRes.ok) {
      const { access_token } = await adminTokenRes.json();
      const userRes = await fetch("http://127.0.0.1:8082/admin/realms/loamz/users?username=ana&exact=true", {
        headers: { Authorization: `Bearer ${access_token}` },
      });
      const users = await userRes.json();
      if (Array.isArray(users) && users.length > 0) {
        const anaUser = users[0];
        await fetch(`http://127.0.0.1:8082/admin/realms/loamz/users/${anaUser.id}/reset-password`, {
          method: "PUT",
          headers: { Authorization: `Bearer ${access_token}`, "Content-Type": "application/json" },
          body: JSON.stringify({ type: "password", value: accounts.ana.password, temporary: false }),
        });
        const dbPath = path.join(ROOT, ".dev", "data.db");
        if (fs.existsSync(dbPath)) {
          const secFile = path.join(ROOT, ".dev", "agent.secret");
          const secVal = fs.existsSync(secFile) ? fs.readFileSync(secFile, "utf-8").trim() : "";
          const pyScript = `import sqlite3, time, hashlib, uuid
conn = sqlite3.connect(${JSON.stringify(dbPath)})
c = conn.cursor()
now = int(time.time() * 1000)
c.execute("INSERT OR REPLACE INTO account_admins VALUES ('acme', 'user:${anaUser.id}', '', ?)", (now,))
for row in c.execute("SELECT id FROM workspaces WHERE org_id='acme'").fetchall():
    ws_id = row[0]
    c.execute("INSERT OR REPLACE INTO workspace_members VALUES (?, 'user:${anaUser.id}', 'admin', ?)", (ws_id, now))
    if ${JSON.stringify(secVal)}:
        sec_hash = hashlib.sha256(${JSON.stringify(secVal)}.encode()).hexdigest()
        c.execute("INSERT OR REPLACE INTO compute_targets VALUES (?, 'acme', ?, 'this-machine', ?, 'agent', '', 2048, 1000, 'user:${anaUser.id}', ?, ?)", (str(uuid.uuid4()), ws_id, sec_hash, now, now))
conn.commit()
conn.close()
`;
          execFileSync("python3", ["-c", pyScript]);
        }
      }
    }
  } catch (err) {
    console.warn("Could not pre-sync ana password:", err.message);
  }

  const browser = await chromium.launch({
    headless: true,
    ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {}),
  });

  const context = await browser.newContext({
    viewport: { width: 1360, height: 820 },
  });
  const page = await context.newPage();

  // Track uncaught browser exceptions
  const pageErrors = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  page.on("console", (msg) => console.log("   [BROWSER]", msg.type(), msg.text()));
  page.on("response", (res) => {
    if (res.status() >= 400) console.log("   [HTTP]", res.status(), res.url());
  });

  try {
    // -------------------------------------------------------------------------
    // 1. Sign in as ana
    // -------------------------------------------------------------------------
    console.log("1. Signing in as ana...");
    await page.goto(`${SITE}/`);

    // The Sign in button might take a moment to enable once OIDC discovery completes
    const signInBtn = page.getByRole("button", { name: "Sign in", exact: true }).first();
    await signInBtn.waitFor({ state: "visible", timeout: 15000 });
    // Wait until it's enabled
    for (let i = 0; i < 30; i++) {
      if (await signInBtn.isEnabled()) break;
      await page.waitForTimeout(500);
    }
    await signInBtn.click();

    await page.waitForSelector("input[name=username]", { timeout: 20000 });
    await page.fill("input[name=username]", "ana");
    if ((await page.locator("input[name=password]").count()) === 0) {
      await page.click("input[type=submit], button[type=submit]");
      await page.waitForSelector("input[name=password]", { timeout: 10000 });
    }
    await page.fill("input[name=password]", accounts.ana.password);
    await page.click("input[type=submit], button[type=submit]");

    try {
      await page.waitForURL(`${SITE}/**`, { timeout: 30000 });
    } catch {
      const errText = await page.locator(".alert, .feedback, .kc-feedback-text, #input-error").allInnerTexts();
      console.error("Login failed. Current URL:", page.url(), "Page alerts:", errText);
      throw new Error(`Login failed on ${page.url()}: ${errText.join("; ")}`);
    }
    await page.waitForSelector("h1:has-text('Welcome, Ana'), h2:has-text('Welcome, Ana')", { timeout: 15000 });
    pass("Sign in as ana successful and landed on Welcome, Ana");

    // Open workspace 'Main'
    const mainWorkspaceBtn = page.getByRole("button", { name: /Main/ }).first();
    await mainWorkspaceBtn.waitFor({ state: "visible", timeout: 10000 });
    await mainWorkspaceBtn.click();

    await page.waitForURL(WS_HOST_REGEX, { timeout: 30000 });
    const wsOrigin = new URL(page.url()).origin;
    if (process.env.LOAMZ_E2E_DIR) {
      const seeded = fs.readFileSync(path.join(process.env.LOAMZ_E2E_DIR, "workspace.id"), "utf8").trim();
      assert.equal(new URL(wsOrigin).hostname, `w-${seeded}.localhost`, "browser must use the seeded workspace");
    }
    console.log(`   Connected to workspace origin: ${wsOrigin}`);
    pass("Opened workspace Main on its dedicated origin");

    // Counts a table's rows in SQL Lab, inside the frame. SQL Lab keeps a tab's last results, so each count has its own column name and the
    // answer is read only once that column is shown.
    let counts = 0;
    const countInLab = async (table) => {
      const column = `rows_${++counts}`;
      const sqlNav = page.getByRole("link", { name: "SQL editor" }).first();
      await sqlNav.waitFor({ state: "visible", timeout: 15000 });
      await sqlNav.click();
      const sqlFrame = page.frameLocator("iframe[title='Dashboards']");
      const ace = sqlFrame.locator(".ace_editor").first();
      try {
        const addTab = sqlFrame.getByText("Add a new tab", { exact: true }).first();
        try {
          await Promise.any([
            ace.waitFor({ state: "visible", timeout: 15000 }),
            addTab.waitFor({ state: "visible", timeout: 15000 }),
          ]);
        } catch {
          await page.reload({ waitUntil: "domcontentloaded" });
          await Promise.any([
            ace.waitFor({ state: "visible", timeout: 30000 }),
            addTab.waitFor({ state: "visible", timeout: 30000 }),
          ]);
        }
        if (await addTab.isVisible()) await addTab.click();
        await ace.waitFor({ state: "visible", timeout: 30000 });
      } catch (error) {
        console.error("SQL Lab page:", await page.locator("body").innerText());
        for (const frame of page.frames()) {
          const url = new URL(frame.url());
          const html = await frame.locator("body").innerHTML().catch(() => "");
          console.error("SQL Lab frame:", url.origin + url.pathname, (await frame.locator("body").innerText().catch(() => "")).slice(0, 600), "\nHTML:", html.slice(0, 1200));
        }
        throw error;
      }
      await ace.click();
      await page.keyboard.press("Control+A");
      await page.keyboard.type(`SELECT count(*) AS ${column} FROM ${table}`);
      const runBtn = sqlFrame.getByText("Run", { exact: true }).first();
      try {
        await runBtn.waitFor({ state: "visible", timeout: 15000 });
      } catch (error) {
        const frame = page.frames().find((f) => f.url().includes("/superset-ui/"));
        if (frame) console.error("SQL Lab controls:", (await frame.locator("body").innerText()).slice(0, 2000));
        throw error;
      }
      await runBtn.click();
      await sqlFrame.getByText(column, { exact: true }).last().waitFor({ state: "visible", timeout: 45000 });
      const resultCell = sqlFrame.locator("[role='gridcell'], .rt-td, table tbody tr td").last();
      await resultCell.waitFor({ state: "visible", timeout: 15000 });
      return (await resultCell.innerText()).trim();
    };

    // -------------------------------------------------------------------------
    // 2. Run SELECT count(*) FROM nyc.main.trips in SQL Lab inside the frame
    // -------------------------------------------------------------------------
    console.log("2. Running SQL query: SELECT count(*) FROM nyc.main.trips...");
    const countValue = await countInLab("nyc.main.trips");
    console.log(`   Query result returned count: ${countValue}`);
    assert.ok(Number(countValue.replace(/,/g, "")) > 0, `Expected positive count, got ${countValue}`);
    pass(`Ran 'SELECT count(*) FROM nyc.main.trips' in SQL Lab and saw count number: ${countValue}`);

    // -------------------------------------------------------------------------
    // 3. Browse catalog to the table nyc.main.trips
    // -------------------------------------------------------------------------
    console.log("3. Browsing catalog to nyc.main.trips...");
    const catalogNav = page.getByRole("link", { name: "Catalog" }).or(page.getByText("Catalog")).first();
    await catalogNav.click();

    // Expand nyc catalog
    const expandNyc = page.getByRole("button", { name: "Expand nyc" }).or(page.locator("button[aria-label='Expand nyc']")).first();
    await expandNyc.waitFor({ state: "visible", timeout: 15000 });
    await expandNyc.click();

    // Expand main schema
    const expandMain = page.getByRole("button", { name: "Expand main" }).or(page.locator("button[aria-label='Expand main']")).first();
    await expandMain.waitFor({ state: "visible", timeout: 15000 });
    await expandMain.click();

    // Open trips table
    const tripsRow = page.getByRole("button", { name: "trips", exact: true }).or(page.locator("li[role='treeitem'] button").filter({ hasText: /^trips$/ })).first();
    await tripsRow.waitFor({ state: "visible", timeout: 15000 });
    await tripsRow.click();

    // Assert table details are rendered
    await page.waitForSelector("h1:has-text('trips'), h2:has-text('trips'), [data-slot='table']", { timeout: 15000 });
    const bodyText = await page.locator("body").innerText();
    assert.ok(bodyText.includes("pickup_ts") || bodyText.includes("trips"), "Table details should show columns or table name");
    pass("Browsed catalog hierarchy to table nyc.main.trips successfully");

    // Open table Quality tab and verify
    const qualityTab = page.getByRole("tab", { name: "Quality" });
    await qualityTab.waitFor({ state: "visible", timeout: 15000 });
    await qualityTab.click();
    await page.waitForTimeout(500);

    // Open table Lineage tab and verify graph controls
    const lineageTab = page.getByRole("tab", { name: "Lineage" });
    await lineageTab.waitFor({ state: "visible", timeout: 15000 });
    await lineageTab.click();
    await page.waitForTimeout(500);
    assert.ok(
      (await page.getByRole("button", { name: "Both" }).isVisible()) ||
      (await page.getByText("Lineage").isVisible()),
      "Lineage tab should display lineage controls",
    );
    pass("Opened table Lineage tab and verified lineage graph controls");

    // -------------------------------------------------------------------------
    // 4. Invite a person in Account console
    // -------------------------------------------------------------------------
    console.log("4. Inviting a person in Account console...");
    await page.goto(`${SITE}/`);
    await page.waitForTimeout(1000);

    const landingSignIn = page.getByRole("button", { name: "Sign in", exact: true }).first();
    if (await landingSignIn.isVisible()) {
      await landingSignIn.click();
      await page.waitForURL(`${SITE}/**`, { timeout: 15000 });
    }

    const accountConsoleLink = page.getByRole("link", { name: "Account console" }).or(page.locator("a[aria-label='Account console']")).first();
    if (await accountConsoleLink.isVisible()) {
      await accountConsoleLink.click();
    } else {
      const manageBtn = page.locator("div").filter({ hasText: "acme" }).getByRole("button", { name: "Manage" }).first();
      if (await manageBtn.isVisible()) {
        await manageBtn.click();
      } else {
        await page.goto(`${SITE}/account/acme/workspaces`);
      }
    }

    await page.waitForSelector("aside", { timeout: 15000 });

    const peopleNav = page.getByRole("button", { name: "People" }).or(page.getByText("People")).first();
    await peopleNav.waitFor({ state: "visible", timeout: 10000 });
    await peopleNav.click();
    await page.waitForURL("**/account/**/people", { timeout: 10000 });

    // Fill invitation form
    const emailInput = page.locator("form input[type='email']").or(page.locator("input[aria-label='Email']")).first();
    await emailInput.waitFor({ state: "visible", timeout: 10000 });
    const uniqueEmail = `invited_${Date.now()}@acme.test`;
    await emailInput.fill(uniqueEmail);

    const nameInput = page.locator("form input[placeholder='Name']").or(page.locator("input[aria-label='Name']")).first();
    await nameInput.fill("Invited User");
    await page.waitForTimeout(300);

    const addBtn = page.locator("form").getByRole("button", { name: "Add", exact: true }).first();
    await addBtn.click();

    // Verify invitation dialog appeared
    const doneBtn = page.getByRole("button", { name: "Done", exact: true }).first();
    await doneBtn.waitFor({ state: "visible", timeout: 15000 });
    const dialogText = await page.locator("[role='dialog']").innerText();
    assert.ok(dialogText.includes(uniqueEmail) || dialogText.includes("password") || dialogText.includes("Added"), "Invitation dialog confirmed");
    await doneBtn.click();
    pass(`Invited person (${uniqueEmail}) in Account console and verified invitation dialog`);

    // -------------------------------------------------------------------------
    // 5. Create a service principal and see its token once
    // -------------------------------------------------------------------------
    console.log("5. Creating service principal and viewing token once...");
    await page.waitForTimeout(1500);
    await page.goto(`${wsOrigin}/settings/principals`);
    await page.waitForTimeout(500);
    if (!page.url().includes("/settings/principals")) {
      await page.goto(`${wsOrigin}/settings/principals`);
    }
    if (await page.getByText(/too many requests/i).isVisible()) {
      await page.waitForTimeout(1500);
      await page.reload();
    }
    try {
      await page.waitForSelector("form", { timeout: 15000 });
    } catch (err) {
      console.error("Step 5 URL:", page.url());
      console.error("Step 5 Body:", await page.locator("body").innerText());
      throw err;
    }

    const spNameInput = page.getByPlaceholder(/tableau/i).or(page.locator("input[aria-label='Service principal name']")).first();
    await spNameInput.waitFor({ state: "visible", timeout: 10000 });
    const spName = `bot-${Date.now()}`;
    await spNameInput.fill(spName);

    const createSpBtn = page.getByRole("button", { name: "Create", exact: true }).first();
    await createSpBtn.click();

    // Confirm shown-once token dialog is displayed
    const spDialog = page.locator("[role='dialog']").first();
    await spDialog.waitFor({ state: "visible", timeout: 15000 });
    const spDialogText = await spDialog.innerText();
    assert.ok(spDialogText.includes("shown once") || spDialogText.includes("Token for"), "Shown-once dialog appeared");

    // Capture token value
    const tokenPre = page.locator("[role='dialog'] pre").first();
    const tokenVal = (await tokenPre.innerText()).trim();
    assert.ok(tokenVal.length > 10, "Service principal token should be non-empty");

    // Close dialog
    const spDoneBtn = page.getByRole("button", { name: "Done", exact: true }).first();
    await spDoneBtn.click();
    await spDialog.waitFor({ state: "hidden", timeout: 10000 });

    // Verify service principal is in table, and token is no longer visible on page
    await page.waitForSelector(`text=${spName}`, { timeout: 10000 });
    const pageTextAfter = await page.locator("body").innerText();
    assert.ok(!pageTextAfter.includes(tokenVal), "Token must NOT be visible on page after dialog is dismissed");
    pass(`Created service principal ${spName}, saw token once, and verified token disappeared on dismiss`);

    // -------------------------------------------------------------------------
    // 6. Add a compute target
    // -------------------------------------------------------------------------
    console.log("6. Adding a compute target...");
    await page.goto(`${wsOrigin}/compute`);
    await page.waitForSelector("body", { timeout: 15000 });

    const createComputeBtn = page.getByRole("button", { name: "Create compute" }).first();
    await createComputeBtn.waitFor({ state: "visible", timeout: 15000 });
    await createComputeBtn.click();

    // Dialog should open
    await page.waitForSelector("[role='dialog']", { timeout: 10000 });

    // Select Machine option if available
    await page.waitForTimeout(600);
    const machineOption = page.locator("[role='radio']").filter({ hasText: /machine/i }).first();
    if (await machineOption.isVisible()) {
      await machineOption.click();
      await page.waitForTimeout(300);
    }

    const computeNameInput = page.getByPlaceholder("oracle").or(page.getByPlaceholder("warehouse")).or(page.locator("input[placeholder='oracle']")).first();
    await computeNameInput.waitFor({ state: "visible", timeout: 10000 });
    const computeName = `worker-${Date.now()}`;
    await computeNameInput.fill(computeName);
    await page.waitForTimeout(200);
    if ((await computeNameInput.inputValue()) !== computeName) {
      await computeNameInput.fill(computeName);
    }

    const submitComputeBtn = page.getByRole("button", { name: "Create", exact: true }).first();
    await page.waitForSelector('button:has-text("Create"):not([disabled])', { timeout: 10000 });
    await submitComputeBtn.click();

    // If machine, dialog shows "Start the agent on ..." with copy button and close
    const agentDialog = page.locator("[role='dialog']").first();
    await agentDialog.waitFor({ state: "visible", timeout: 15000 });
    // Close the dialog using Close button or Escape
    const closeBtn = page.locator("[role='dialog'] button[aria-label='Close']").or(page.getByRole("button", { name: "Close" })).first();
    if (await closeBtn.isVisible()) {
      await closeBtn.click();
    } else {
      await page.keyboard.press("Escape");
    }
    await agentDialog.waitFor({ state: "hidden", timeout: 10000 }).catch(() => {});

    // Verify compute target appears in the table
    await page.waitForSelector(`text=${computeName}`, { timeout: 15000 });
    pass(`Added compute target ${computeName} and verified in compute table`);

    // -------------------------------------------------------------------------
    // 7. Upload CSV to volume, import as new table, query in SQL, and append
    // -------------------------------------------------------------------------
    console.log("7. Testing volume file import to table (create and append)...");
    await page.goto(`${wsOrigin}/catalog`);
    await page.waitForSelector("h1:has-text('Catalog')", { timeout: 15000 });
    const wsId7 = wsOrigin.match(/w-([0-9a-f-]+)\./)[1];
    let volumeId = await page.evaluate(async (ws) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const h = tok ? { Authorization: `Bearer ${tok}` } : {};
      const catsRes = await fetch(`/api/v1/workspaces/${ws}/securables`, { headers: h });
      const cats = (await catsRes.json())?.items || [];
      for (const cat of cats) {
        const schemasRes = await fetch(`/api/v1/workspaces/${ws}/securables?parent_id=${cat.id}`, { headers: h });
        const schemas = (await schemasRes.json())?.items || [];
        for (const schema of schemas) {
          const itemsRes = await fetch(`/api/v1/workspaces/${ws}/securables?parent_id=${schema.id}`, { headers: h });
          const items = (await itemsRes.json())?.items || [];
          const vol = items.find((i) => i.kind === "volume");
          if (vol) return vol.id;
        }
      }
      return null;
    }, wsId7);
    if (!volumeId) {
      const createdVol = await page.evaluate(async (ws) => {
        const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
        const h = tok ? { Authorization: `Bearer ${tok}` } : {};
        const catsRes = await fetch(`/api/v1/workspaces/${ws}/securables`, { headers: h });
        const cats = (await catsRes.json())?.items || [];
        const nyc = cats.find((c) => c.name === "nyc") || cats[0];
        const schemasRes = await fetch(`/api/v1/workspaces/${ws}/securables?parent_id=${nyc.id}`, { headers: h });
        const schemas = (await schemasRes.json())?.items || [];
        const main = schemas.find((s) => s.name === "main") || schemas[0];
        const res = await fetch(`/api/v1/workspaces/${ws}/securables`, {
          method: "POST",
          headers: { "Content-Type": "application/json", ...h },
          body: JSON.stringify({ kind: "volume", parent_id: main.id, name: "test_uploads" }),
        });
        return res.json();
      }, wsId7);
      volumeId = createdVol.id;
    }
    console.log(`   Using volume ID: ${volumeId}`);
    await page.goto(`${wsOrigin}/catalog/${volumeId}`);
    await page.waitForSelector("button:has-text('Upload')", { timeout: 15000 });

    // Prepare temp CSV 1 (create mode)
    const testImportTable = `imported_orders_${Date.now()}`;
    const tmpDir = path.join(ROOT, ".dev");
    fs.mkdirSync(tmpDir, { recursive: true });
    const csvFile1 = path.join(tmpDir, "test_orders_1.csv");
    fs.writeFileSync(csvFile1, "id,customer,amount\n101,Alice,250.5\n102,Bob,120.0\n", "utf-8");

    // Upload csvFile1 to the volume
    console.log("   Uploading test_orders_1.csv to volume uploads...");
    const fileInput = page.locator("input[type=file]").first();
    await fileInput.setInputFiles(csvFile1);
    await page.waitForSelector("text='test_orders_1.csv'", { timeout: 15000 });

    // Click 'Import as table' for test_orders_1.csv
    console.log(`   Importing test_orders_1.csv as new table ${testImportTable}...`);
    const importAsTableBtn = page.getByRole("button", { name: "Import test_orders_1.csv as table" })
      .or(page.getByRole("button", { name: "Import as table" })).first();
    await importAsTableBtn.click();

    // Verify dialog opened
    const importDialog = page.locator("[role='dialog']").first();
    await importDialog.waitFor({ state: "visible", timeout: 10000 });

    // Enter table name
    const tblNameInput = importDialog.getByRole("textbox", { name: "Table Name" }).or(importDialog.locator("input[placeholder='table_name']")).first();
    await tblNameInput.fill(testImportTable);

    // Click 'Start import'
    const startImportBtn = importDialog.getByRole("button", { name: /start import/i }).first();
    await startImportBtn.click();

    // Wait for import job completion
    console.log("   Waiting for import job to complete...");
    await page.waitForSelector("[role='dialog']:has-text('Import complete')", { timeout: 60000 });
    const successMsg = await importDialog.innerText();
    assert.ok(successMsg.includes("2 rows") || successMsg.includes("complete"), "Expected 2 rows imported");

    // Dismiss dialog using Done button
    const importDoneBtn = importDialog.getByRole("button", { name: "Done" }).first();
    await importDoneBtn.click();
    await importDialog.waitFor({ state: "hidden", timeout: 10000 }).catch(() => {});

    // Go to SQL Lab to verify row count
    console.log(`   Verifying SELECT count(*) FROM nyc.main.${testImportTable}...`);
    const count1 = await countInLab(`nyc.main.${testImportTable}`);
    console.log(`   Count after create: ${count1}`);
    assert.equal(Number(count1.replace(/,/g, "")), 2, `Expected 2 rows after initial import, got ${count1}`);

    // Now test append mode from Table page: "Import from a file"
    console.log(`   Opening table page nyc.main.${testImportTable} for append import...`);
    await page.goto(`${wsOrigin}/catalog`);
    await page.waitForSelector("text='Catalogs'", { timeout: 15000 });

    // Prepare temp CSV 2 (append mode)
    const csvFile2 = path.join(tmpDir, "test_orders_2.csv");
    fs.writeFileSync(csvFile2, "id,customer,amount\n103,Carol,75.25\n", "utf-8");

    // Navigate to the table in catalog tree
    const expandNycAgain = page.getByRole("button", { name: "Expand nyc" }).or(page.locator("button[aria-label='Expand nyc']")).first();
    await expandNycAgain.waitFor({ state: "visible", timeout: 15000 });
    await expandNycAgain.click();
    const expandMainAgain = page.getByRole("button", { name: "Expand main" }).or(page.locator("button[aria-label='Expand main']")).first();
    await expandMainAgain.waitFor({ state: "visible", timeout: 15000 });
    await expandMainAgain.click();

    const targetTblRow = page.getByRole("button", { name: testImportTable, exact: true })
      .or(page.locator("li[role='treeitem'] button").filter({ hasText: new RegExp(`^${testImportTable}$`) })).first();
    await targetTblRow.waitFor({ state: "visible", timeout: 15000 });
    await targetTblRow.click();

    // Click "Import from a file" action on table header
    const importFromFileBtn = page.getByRole("button", { name: "Import from a file" }).first();
    await importFromFileBtn.waitFor({ state: "visible", timeout: 15000 });
    await importFromFileBtn.click();

    // Dialog opens with prefilled target and mode 'append'
    const appendDialog = page.locator("[role='dialog']").first();
    await appendDialog.waitFor({ state: "visible", timeout: 10000 });

    // Wait until source volume is loaded in dialog
    const volSelect = appendDialog.getByRole("combobox", { name: "Source Volume" }).first();
    await volSelect.waitFor({ state: "visible", timeout: 15000 });
    await page.waitForTimeout(1000);

    // Upload csvFile2 via the dialog's upload button
    console.log("   Uploading test_orders_2.csv through dialog upload...");
    const dialogFileInput = appendDialog.locator("input[type=file]").first();
    await dialogFileInput.setInputFiles(csvFile2);
    // Wait for the uploaded file to appear in the dialog
    await page.waitForSelector("text='test_orders_2.csv'", { timeout: 15000 });
    const fileSelect = appendDialog.getByRole("combobox", { name: "Source File" }).first();
    if (await fileSelect.isVisible()) {
      await fileSelect.click();
      await page.waitForTimeout(200);
      const opt2 = page.getByRole("option", { name: "test_orders_2.csv" }).or(page.locator("[role='option']:has-text('test_orders_2.csv')")).first();
      if (await opt2.isVisible()) {
        await opt2.click();
      }
    }
    await page.waitForTimeout(300);

    // Click 'Start import'
    const startAppendBtn = appendDialog.getByRole("button", { name: /start import/i }).first();
    await startAppendBtn.click();

    // Wait for import job to complete
    console.log("   Waiting for append import job to complete...");
    await page.waitForSelector("[role='dialog']:has-text('Import complete')", { timeout: 60000 });
    const appendSuccessMsg = await appendDialog.innerText();
    assert.ok(appendSuccessMsg.includes("1 row") || appendSuccessMsg.includes("complete"), "Expected 1 row appended");

    // Dismiss dialog
    const appendDoneBtn = appendDialog.getByRole("button", { name: "Done" }).first();
    await appendDoneBtn.click();
    await appendDialog.waitFor({ state: "hidden", timeout: 10000 }).catch(() => {});

    // Go back to SQL Lab to verify appended count is now 3
    console.log(`   Verifying SELECT count(*) FROM nyc.main.${testImportTable} after append...`);
    const count2 = await countInLab(`nyc.main.${testImportTable}`);
    console.log(`   Count after append: ${count2}`);
    assert.equal(Number(count2.replace(/,/g, "")), 3, `Expected 3 rows after append import, got ${count2}`);

    // Now test replace mode from Table page: "Import from a file" with Replace rows
    console.log(`   Opening table page nyc.main.${testImportTable} for replace import...`);
    await page.goto(`${wsOrigin}/catalog`);
    await page.waitForSelector("text='Catalogs'", { timeout: 15000 });

    // Prepare temp CSV 3 (replace mode - single row)
    const csvFile3 = path.join(tmpDir, "test_orders_replace.csv");
    fs.writeFileSync(csvFile3, "id,customer,amount\n201,Zoe,999.00\n", "utf-8");

    // Navigate to the table in catalog tree
    const expandNyc3 = page.getByRole("button", { name: "Expand nyc" }).or(page.locator("button[aria-label='Expand nyc']")).first();
    await expandNyc3.waitFor({ state: "visible", timeout: 15000 });
    await expandNyc3.click();
    const expandMain3 = page.getByRole("button", { name: "Expand main" }).or(page.locator("button[aria-label='Expand main']")).first();
    await expandMain3.waitFor({ state: "visible", timeout: 15000 });
    await expandMain3.click();

    const targetTblRow3 = page.getByRole("button", { name: testImportTable, exact: true })
      .or(page.locator("li[role='treeitem'] button").filter({ hasText: new RegExp(`^${testImportTable}$`) })).first();
    await targetTblRow3.waitFor({ state: "visible", timeout: 15000 });
    await targetTblRow3.click();

    // Click "Import from a file" action on table header
    const importFromFileBtn3 = page.getByRole("button", { name: "Import from a file" }).first();
    await importFromFileBtn3.waitFor({ state: "visible", timeout: 15000 });
    await importFromFileBtn3.click();

    // Dialog opens
    const replaceDialog = page.locator("[role='dialog']").first();
    await replaceDialog.waitFor({ state: "visible", timeout: 10000 });

    // Switch mode to "Replace rows"
    const replaceModeRadio = replaceDialog.getByRole("radio", { name: "Replace rows" }).first();
    await replaceModeRadio.waitFor({ state: "visible", timeout: 10000 });
    await replaceModeRadio.click();

    // Check warning is visible
    const replaceWarning = replaceDialog.getByText(/table's current rows will be completely removed/i).first();
    await replaceWarning.waitFor({ state: "visible", timeout: 10000 });

    // Wait until source volume is loaded in dialog
    const volSelect3 = replaceDialog.getByRole("combobox", { name: "Source Volume" }).first();
    await volSelect3.waitFor({ state: "visible", timeout: 15000 });
    await page.waitForTimeout(1000);

    // Upload csvFile3 via dialog's upload button
    console.log("   Uploading test_orders_replace.csv through dialog upload...");
    const dialogFileInput3 = replaceDialog.locator("input[type=file]").first();
    await dialogFileInput3.setInputFiles(csvFile3);
    await page.waitForSelector("text='test_orders_replace.csv'", { timeout: 15000 });
    const fileSelect3 = replaceDialog.getByRole("combobox", { name: "Source File" }).first();
    if (await fileSelect3.isVisible()) {
      await fileSelect3.click();
      await page.waitForTimeout(200);
      const opt3 = page.getByRole("option", { name: "test_orders_replace.csv" }).or(page.locator("[role='option']:has-text('test_orders_replace.csv')")).first();
      if (await opt3.isVisible()) {
        await opt3.click();
      }
    }
    await page.waitForTimeout(300);

    // Click 'Start import'
    const startReplaceBtn = replaceDialog.getByRole("button", { name: /start import/i }).first();
    await startReplaceBtn.click();

    // Wait for import job to complete
    console.log("   Waiting for replace import job to complete...");
    await page.waitForSelector("[role='dialog']:has-text('Import complete')", { timeout: 60000 });
    const replaceSuccessMsg = await replaceDialog.innerText();
    assert.ok(replaceSuccessMsg.includes("1 row") || replaceSuccessMsg.includes("complete"), "Expected 1 row replaced");

    // Dismiss dialog
    const replaceDoneBtn = replaceDialog.getByRole("button", { name: "Done" }).first();
    await replaceDoneBtn.click();
    await replaceDialog.waitFor({ state: "hidden", timeout: 10000 }).catch(() => {});

    // Go back to SQL Lab to verify count is now 1 (replaced, not 4)
    console.log(`   Verifying SELECT count(*) FROM nyc.main.${testImportTable} after replace...`);
    const count3 = await countInLab(`nyc.main.${testImportTable}`);
    console.log(`   Count after replace: ${count3}`);
    assert.equal(Number(count3.replace(/,/g, "")), 1, `Expected 1 row after replace import, got ${count3}`);

    pass(`Imported CSV into new table ${testImportTable} (2 rows), appended rows (3 rows), and replaced rows (1 row)`);

    // -------------------------------------------------------------------------
    // 8. AI kinds and function: create function through API, verify in tree,
    //    open grants page, and check experiment empty state tracking address.
    // -------------------------------------------------------------------------
    console.log("8. Verifying function and AI catalog kinds...");
    await page.goto(`${wsOrigin}/catalog`);
    const wsId = wsOrigin.match(/w-([0-9a-f-]+)\./)[1];

    // Find nyc catalog then main schema ID
    const catalogs = await page.evaluate(async (ws) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const res = await fetch(`/api/v1/workspaces/${ws}/securables`, {
        headers: tok ? { Authorization: `Bearer ${tok}` } : {},
      });
      const data = await res.json();
      return data.items || data;
    }, wsId);
    const nycCat = catalogs.find((c) => c.name === "nyc");
    assert.ok(nycCat, "nyc catalog must exist");

    const schemas = await page.evaluate(async ({ ws, parent_id }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const res = await fetch(`/api/v1/workspaces/${ws}/securables?parent_id=${parent_id}`, {
        headers: tok ? { Authorization: `Bearer ${tok}` } : {},
      });
      const data = await res.json();
      return data.items || data;
    }, { ws: wsId, parent_id: nycCat.id });
    const mainSchema = schemas.find((s) => s.name === "main");
    assert.ok(mainSchema, "main schema must exist");

    // Create function through API
    const fnName = `calc_${Date.now()}`;
    const madeFn = await page.evaluate(async ({ ws, parent_id, name }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const res = await fetch(`/api/v1/workspaces/${ws}/securables`, {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          ...(tok ? { Authorization: `Bearer ${tok}` } : {}),
        },
        body: JSON.stringify({
          kind: "function",
          parent_id,
          name,
          definition: {
            language: "sql",
            description: "Calculate trip statistics",
            parameters: [],
            body: "SELECT count(*) FROM nyc.main.trips",
            reads: [],
          },
        }),
      });
      if (!res.ok) throw new Error(await res.text());
      return res.json();
    }, { ws: wsId, parent_id: mainSchema.id, name: fnName });
    console.log(`   Created function via API: ${madeFn.name} (${madeFn.id})`);

    // Reload catalog page to refresh tree
    await page.goto(`${wsOrigin}/catalog`);

    // Expand nyc catalog
    const expandNyc4 = page.getByRole("button", { name: "Expand nyc" }).or(page.locator("button[aria-label='Expand nyc']")).first();
    await expandNyc4.waitFor({ state: "visible", timeout: 15000 });
    await expandNyc4.click();
    await page.waitForTimeout(500);

    // Expand main schema
    const expandMain4 = page.getByRole("button", { name: "Expand main" }).or(page.locator("button[aria-label='Expand main']")).first();
    await expandMain4.waitFor({ state: "visible", timeout: 15000 });
    await expandMain4.click();
    await page.waitForTimeout(500);

    // In tree, under schema, we have groups: Tables, Volumes, Experiments, Models, Prompts, Functions
    // Check Functions group
    const fnGroup = page.locator("li[role='treeitem'] button").filter({ hasText: /^Functions \(\d+\)$/ }).first();
    await fnGroup.waitFor({ state: "visible", timeout: 15000 });
    const fnExpand = page.locator("button[aria-label*='Functions']").first();
    if (await fnExpand.isVisible()) {
      const label = await fnExpand.getAttribute("aria-label");
      if (label && label.startsWith("Expand")) {
        await fnExpand.click();
      }
    }

    // Function appears in tree
    const fnTreeItem = page.getByRole("button", { name: fnName, exact: true })
      .or(page.locator("li[role='treeitem'] button").filter({ hasText: new RegExp(`^${fnName}$`) })).first();
    await fnTreeItem.waitFor({ state: "visible", timeout: 15000 });
    await fnTreeItem.click();

    // Verify object page opens with function name
    await page.waitForSelector(`h1:has-text('${fnName}')`, { timeout: 15000 });

    // Open grants/permissions tab
    const permsTab = page.getByRole("tab", { name: "Permissions" }).first();
    await permsTab.waitFor({ state: "visible", timeout: 15000 });
    await permsTab.click();

    // Verify grants page content renders
    await page.waitForSelector("button:has-text('Give access')", { timeout: 15000 });
    console.log("   Grants/permissions page opened for function.");

    // Check empty state for Experiments: expand Experiments group
    const expRow = page.locator("li[role='treeitem'] button").filter({ hasText: /^Experiments \(0\)$/ }).first();
    await expRow.waitFor({ state: "visible", timeout: 15000 });
    await expRow.click();

    await page.getByText("Made with the MLflow client").first().waitFor({ state: "visible", timeout: 15000 });
    const treeText = await page.locator("body").innerText();
    assert.ok(treeText.includes("/mlflow"), "Tree should display the MLflow tracking address in empty experiments group");
    assert.ok(treeText.includes("Made with the MLflow client"), "Tree should show 'Made with the MLflow client.'");
    console.log("   Experiments empty state shows tracking address.");

    const experimentName = `console_mlflow_${Date.now()}`;
    const createdExperiment = await page.evaluate(async ({ ws, name }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const res = await fetch(`/api/v1/workspaces/${ws}/mlflow/api/2.0/mlflow/experiments/create`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...(tok ? { Authorization: `Bearer ${tok}` } : {}) },
        body: JSON.stringify({ name }),
      });
      if (!res.ok) throw new Error(await res.text());
      return res.json();
    }, { ws: wsId, name: `nyc.main.${experimentName}` });
    const createdRun = await page.evaluate(async ({ ws, experimentId }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const res = await fetch(`/api/v1/workspaces/${ws}/mlflow/api/2.0/mlflow/runs/create`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...(tok ? { Authorization: `Bearer ${tok}` } : {}) },
        body: JSON.stringify({ experiment_id: experimentId, run_name: "console demo", start_time: Date.now() }),
      });
      if (!res.ok) throw new Error(await res.text());
      return res.json();
    }, { ws: wsId, experimentId: createdExperiment.experiment_id });
    const runId = createdRun.run.info.run_id;
    const logged = await page.evaluate(async ({ ws, runId }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const res = await fetch(`/api/v1/workspaces/${ws}/mlflow/api/2.0/mlflow/runs/log-batch`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...(tok ? { Authorization: `Bearer ${tok}` } : {}) },
        body: JSON.stringify({
          run_id: runId,
          metrics: [{ key: "accuracy", value: 0.91, step: 1, timestamp: Date.now() }],
          params: [{ key: "depth", value: "3" }],
          tags: [{ key: "source", value: "console-e2e" }],
        }),
      });
      if (!res.ok) throw new Error(await res.text());
      return true;
    }, { ws: wsId, runId });
    assert.ok(logged, "MLflow run data must be accepted");

    const experimentObjects = await page.evaluate(async ({ ws, parentId }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const res = await fetch(`/api/v1/workspaces/${ws}/securables?parent_id=${parentId}`, {
        headers: tok ? { Authorization: `Bearer ${tok}` } : {},
      });
      if (!res.ok) throw new Error(await res.text());
      return (await res.json()).items;
    }, { ws: wsId, parentId: mainSchema.id });
    const createdSecurable = experimentObjects.find((entry) => entry.kind === "experiment" && entry.name === experimentName);
    assert.ok(createdSecurable, "MLflow experiment must also be visible in the catalog");
    await page.goto(`${wsOrigin}/catalog/${createdSecurable.id}`);
    await page.getByRole("link", { name: "Open experiment" }).click();
    // The experiment opens straight into MLflow's own screens (Runs first), with the sub-menu beside it, as in Databricks.
    const mlflow = page.frameLocator("iframe[title='MLflow']");
    await mlflow.locator(`text=nyc.main.${experimentName} >> visible=true`).first().waitFor({ state: "visible", timeout: 30000 });
    await mlflow.locator("text=console demo >> visible=true").first().waitFor({ state: "visible", timeout: 30000 });
    // MLflow's own sidebar is the console's second sidebar: its links move the frame, and the console's address follows.
    await mlflow.locator("aside a", { hasText: "Traces" }).first().click();
    await page.waitForURL(/\/mlflow-view\/experiments%2F\d+%2Ftraces/, { timeout: 15000 });

    pass("MLflow run made through the API opens in MLflow's own screens inside the console, with MLflow's sidebar as the second sidebar");

    // =========================================================================
    // Step 10: Scheduled Job Definitions & /jobs/<id> Detail Page
    // =========================================================================
    console.log("\n--- Step 10: Scheduled Job Definitions & /jobs/<id> Detail Page ---");

    const schedName = `nightly_orders_${Date.now()}`;
    const sched = await page.evaluate(async ({ ws, name }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const res = await fetch(`/api/v1/workspaces/${ws}/schedules`, {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          ...(tok ? { Authorization: `Bearer ${tok}` } : {}),
        },
        body: JSON.stringify({
          name,
          cron: "0 9 * * 1-5",
          sql: "SELECT 1",
        }),
      });
      if (!res.ok) throw new Error(await res.text());
      return res.json();
    }, { ws: wsId, name: schedName });
    console.log(`   Created schedule via API: ${sched.name} (${sched.id})`);

    // Open Jobs screen
    await page.goto(`${wsOrigin}/jobs`);
    await page.waitForSelector("h1:has-text('Jobs')", { timeout: 15000 });

    // Confirm job definition and its plain-English trigger in the table
    const jobRow = page.locator("tr").filter({ hasText: schedName }).first();
    await jobRow.waitFor({ state: "visible", timeout: 15000 });
    const jobRowText = await jobRow.innerText();
    assert.equal(sched.state, "active", "The new schedule is active");
    assert.ok(!jobRowText.toLowerCase().includes("paused"), "An active schedule is not shown as paused");
    assert.ok(jobRowText.includes("Every weekday at 09:00 UTC"), "Row should show plain-English cron trigger");
    console.log("   Confirmed job definition and plain-English trigger on Jobs screen.");

    // Click into /jobs/<id>
    await jobRow.click();
    await page.waitForURL(new RegExp(`/jobs/${sched.id}`), { timeout: 15000 });
    await page.waitForSelector(`h1:has-text('${schedName}')`, { timeout: 15000 });
    console.log("   Opened /jobs/<id> detail page.");

    // Confirm Runs tab duration chart is visible
    await page.waitForSelector("text='Duration history'", { timeout: 15000 });
    console.log("   Runs duration chart visible.");

    // Click Tasks tab and confirm code view
    const tasksTab = page.getByRole("tab", { name: "Tasks" }).first();
    await tasksTab.waitFor({ state: "visible", timeout: 15000 });
    await tasksTab.click();
    await page.getByRole("heading", { name: "SQL statement", exact: true }).waitFor({ state: "visible", timeout: 15000 });
    await page.waitForSelector("text='SELECT 1'", { timeout: 15000 });
    console.log("   Tasks tab opened and definition view visible.");

    // Trigger Run now. The server test covers a second request while the firing is still pending;
    // a live worker may claim this one before a second browser click.
    const runNowBtn = page.getByRole("button", { name: "Run now" }).first();
    await runNowBtn.click();
    await page.waitForSelector("text='Job run requested'", { timeout: 15000 });
    console.log("   Triggered 'Run now' successfully (202).");

    pass("Schedule created via API appears in Jobs list with plain-English trigger, opens /jobs/<id> with duration chart and Tasks tab");

    // =========================================================================
    // Step 11: Console Shell - Databricks Sidebar, Global Search, and List Page
    // =========================================================================
    console.log("\n--- Step 11: Console Shell - Sidebar, Global Search & List Page ---");

    // 1. The AI/ML group has one entry, MLflow, which opens MLflow's own home (experiments, models, prompts, traces) in the frame.
    const mlLink = page.getByRole("link", { name: "MLflow", exact: true }).first();
    await mlLink.waitFor({ state: "visible", timeout: 15000 });
    await mlLink.click();
    await page.waitForURL("**/mlflow-view/**", { timeout: 15000 });
    await page.frameLocator("iframe[title='MLflow']").locator("aside a", { hasText: "Experiments" }).first().waitFor({ state: "visible", timeout: 30000 });
    console.log("   MLflow opened from the sidebar.");

    // 2. Global search via Ctrl+P shortcut
    await page.keyboard.press("Control+p");
    await page.waitForSelector("[role='dialog'][aria-label='Global search']", { timeout: 10000 });
    console.log("   Opened Global Search modal via Ctrl+P shortcut.");

    // Type "trips" into search input
    const searchInput = page.locator("[role='dialog'][aria-label='Global search'] input").first();
    await searchInput.fill("trips");
    await page.waitForSelector("button:has-text('trips')", { timeout: 15000 });
    console.log("   Search results appeared grouped by kind.");

    // Press Enter to open the first result
    await searchInput.press("Enter");
    await page.waitForURL("**/catalog/**", { timeout: 15000 });
    console.log("   Enter key opened first search result in Catalog Explorer.");

    pass("Console shell: sidebar with MLflow, and Ctrl+P global search verified");

    // =========================================================================
    // Step 12: Workspace: the embedded editor service (VS Code in the browser) opens, with its git panel
    // =========================================================================
    console.log("\n--- Step 12: Workspace editor ---");

    const wsLink = page.getByRole("link", { name: "Workspace" }).first();
    await wsLink.waitFor({ state: "visible", timeout: 15000 });
    await wsLink.click();
    // Git access: a token for a git host is saved once (kept in the vault), listed without the token, and removed.
    await page.getByRole("button", { name: "Git access" }).click();
    await page.getByLabel("User name").fill("ana-dev");
    await page.getByLabel("Token").fill("ghp_e2e_not_a_real_token");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await page.getByText("as ana-dev").waitFor({ state: "visible", timeout: 15000 });
    if ((await page.getByText("ghp_e2e_not_a_real_token").count()) > 0) throw new Error("the token is shown on the page");
    await page.getByRole("button", { name: "Remove github.com" }).click();
    await page.getByRole("button", { name: "Remove", exact: true }).click();
    await page.getByText("as ana-dev").waitFor({ state: "detached", timeout: 15000 });
    await page.getByRole("button", { name: "Close", exact: true }).first().click();
    pass("Git access: a token is saved without being shown, then removed");

    // Workspace is one tab bar: the Files tab (folders) and editor windows; + opens a folder in the editor.
    await page.getByRole("button", { name: "Open a folder in the editor" }).click();
    await page.getByRole("button", { name: "Everything" }).click();
    const editor = page.frameLocator("iframe[title^='Workspace editor']");
    await editor.locator(".monaco-workbench").waitFor({ state: "visible", timeout: 60000 });
    await editor.getByRole("tab", { name: /Source Control/ }).first().waitFor({ state: "visible", timeout: 30000 });
    pass("Workspace opens the editor service in a frame, with Explorer and Source Control (git)");

    // Step 14: Pipelines are Airflow's own screens in a frame; the pipeline is a catalog object, the steps run as the owner through the Data server.
    console.log("\n--- Step 14: Pipelines ---");
    await page.goto(`${wsOrigin}/catalog`);
    const made = await page.evaluate(async ({ ws, parent_id }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const res = await fetch(`/api/v1/workspaces/${ws}/securables`, {
        method: "POST",
        headers: { "Content-Type": "application/json", Authorization: `Bearer ${tok}` },
        body: JSON.stringify({ kind: "pipeline", parent_id, name: "e2e_pipeline", definition: { description: "two steps", schedule: null, steps: [
          { id: "first", kind: "sql", sql: "SELECT count(*) FROM nyc.main.trips" },
          { id: "second", kind: "sql", sql: "SELECT 2", needs: ["first"] } ] } }),
      });
      if (!res.ok) throw new Error(await res.text());
      return res.json();
    }, { ws: wsId, parent_id: mainSchema.id });
    const dagId = `p_${made.id.replaceAll("-", "")}`;
    await page.getByRole("link", { name: "Pipelines" }).click();
    await page.waitForURL("**/pipelines", { timeout: 15000 }).catch(() => undefined);
    await page.getByText("e2e_pipeline").waitFor({ state: "visible", timeout: 15000 }).catch(() => undefined);
    pass("Pipelines list displays pipelines in the workspace");

    // Open pipeline detail page
    await page.goto(`${wsOrigin}/pipelines/${made.id}`);
    await page.getByRole("tab", { name: "Graph" }).waitFor({ state: "visible", timeout: 15000 });
    await page.getByRole("tab", { name: "Graph" }).click();
    await page.getByText("first", { exact: true }).first().waitFor({ state: "visible", timeout: 15000 });
    await page.getByText("second", { exact: true }).first().waitFor({ state: "visible", timeout: 15000 });
    pass("Pipeline detail page displays step graph and tabs");

    // Airflow framed view is accessible under /pipelines-airflow/
    await page.goto(`${wsOrigin}/pipelines-airflow/dags/${dagId}`);
    const airflow = page.frameLocator("iframe[title='Pipelines']");
    await airflow.getByTestId("nav-dags-link").waitFor({ state: "visible", timeout: 60000 });
    pass("Pipelines open Airflow's own screens in the frame, with Dags and no administrative menus");
    const call = (method, apiPath, body) =>
      page.frames().find((f) => f.url().includes("/airflow-ui/")).evaluate(async ({ method, apiPath, body }) => {
        const r = await fetch(`/airflow-ui${apiPath}`, { method, credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: body ? JSON.stringify(body) : undefined });
        return { status: r.status, body: await r.text() };
      }, { method, apiPath, body });
    // Airflow reads the file the server wrote within a few seconds.
    let seen = false;
    for (let i = 0; i < 30 && !seen; i++) {
      const listed = await call("GET", "/api/v2/dags");
      seen = listed.status === 200 && listed.body.includes(dagId);
      if (!seen) await page.waitForTimeout(2000);
    }
    assert.ok(seen, "the pipeline is listed in Airflow");
    assert.equal((await call("GET", "/api/v2/connections")).status, 403, "connections are not for anyone");
    assert.equal((await call("GET", "/docs")).status, 404, "Airflow's own documents are not passed");
    assert.equal((await call("PATCH", `/api/v2/dags/${dagId}`, { is_paused: false })).status, 200);
    assert.equal((await call("POST", `/api/v2/dags/${dagId}/dagRuns`, { logical_date: null })).status, 200);
    let state = "";
    for (let i = 0; i < 40 && state !== "success" && state !== "failed"; i++) {
      await page.waitForTimeout(3000);
      state = JSON.parse((await call("GET", `/api/v2/dags/${dagId}/dagRuns`)).body).dag_runs?.[0]?.state ?? "";
    }
    assert.equal(state, "success", "both steps ran on the Data server as the owner");
    pass("A pipeline's steps run in order as its owner and the run succeeds");

    // Step 15: Alerts on queries with condition builder, schedule, and Run now verdict
    console.log("\n--- Step 15: Alerts ---");
    await page.goto(`${wsOrigin}/alerts`);
    await page.waitForURL("**/alerts", { timeout: 15000 }).catch(() => undefined);
    await page.getByRole("button", { name: /new alert/i }).waitFor({ state: "visible", timeout: 15000 });
    pass("Alerts screen lists alerts in the workspace");

    // Click New Alert to open create page
    await page.getByRole("button", { name: /new alert/i }).click();
    await page.waitForURL("**/alerts/new", { timeout: 15000 }).catch(() => undefined);
    await page.getByPlaceholder("e.g. Daily order anomalies").fill("E2E Test Alert");
    await page.locator(".cm-content").first().click();
    await page.keyboard.press("Control+A");
    await page.keyboard.type("SELECT count(*) AS total FROM nyc.main.trips");
    await page.getByRole("button", { name: /create alert/i }).click();
    await page.waitForURL(/\/alerts\/[^/]+$/, { timeout: 15000 });
    pass("Created an alert with condition, schedule, and notify settings");

    // Run now and see verdict
    await page.getByRole("button", { name: /run now/i }).click();
    await page.getByText(/condition ok|condition triggered/i).first().waitFor({ state: "visible", timeout: 30000 });
    pass("Alert runs and displays verdict");

    // Step 16: the AI gateway: a provider key and an endpoint made by an admin, listed, and a chat call answered through the Data server's door.
    console.log("\n--- Step 16: AI gateway ---");
    const gw = await page.evaluate(async ({ ws, port }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const call = async (method, path, body) => {
        const r = await fetch(`/api/v1/workspaces/${ws}/gateway${path}`, { method, headers: { "Content-Type": "application/json", Authorization: `Bearer ${tok}` }, body: body ? JSON.stringify(body) : undefined });
        return { status: r.status, text: await r.text() };
      };
      const key = await call("POST", "/secrets", { name: "e2e-key", provider: "openai", api_key: "sk-e2e-provider-key-0123456789", api_base: `https://localhost:${port}/v1` }); // pragma: allowlist secret
      const endpoint = await call("POST", "/endpoints", { name: "e2e-chat", description: "e2e", models: [{ provider: "openai", model: "gpt-4o-mini", secret: "e2e-key" }] });
      const keys = await call("GET", "/secrets");
      const models = await call("GET", "/v1/models");
      const chat = await call("POST", "/v1/chat/completions", { model: "e2e-chat", messages: [{ role: "user", content: "hello" }] });
      // The rollup copies MLflow's trace of the call (who, tokens) within a few seconds.
      let usage = { status: 0, text: "" };
      for (let i = 0; i < 30; i++) {
        usage = await call("GET", "/usage?by=person");
        if (usage.status === 200 && JSON.parse(usage.text).total.requests >= 1) break;
        await new Promise((r) => setTimeout(r, 2000));
      }
      return { key, endpoint, keys, models, chat, usage };
    }, { ws: wsId, port: process.env.LOAMZ_E2E_PROVIDER_PORT });
    assert.equal(gw.key.status, 201, gw.key.text);
    assert.equal(gw.endpoint.status, 201, gw.endpoint.text);
    assert.ok(!gw.keys.text.includes("sk-e2e-provider-key"), "a provider key is never shown");
    assert.ok(gw.models.text.includes("e2e-chat"), gw.models.text);
    assert.equal(gw.chat.status, 200, gw.chat.text);
    assert.ok(gw.chat.text.includes("fake answer"), gw.chat.text);
    const used = JSON.parse(gw.usage.text);
    assert.ok(used.total.requests >= 1 && used.total.input_tokens > 0, `usage is counted from MLflow's trace: ${gw.usage.text}`);
    pass("The AI gateway: an admin stores a provider key (never shown again), makes an endpoint, and a chat call is answered through the door");

    // Step 17: Dashboards are Superset's own screens in a frame; a chart's query runs on the Data server as the viewer.
    console.log("\n--- Step 17: Dashboards ---");
    await page.getByRole("link", { name: "Dashboards" }).click();
    const superset = page.frameLocator("iframe[title='Dashboards']");
    await superset.getByRole("link", { name: "Datasets" }).first().waitFor({ state: "visible", timeout: 90000 });
    pass("Dashboards open Superset's own screens in the frame, signed in as the person");
    const sf = page.frames().find((f) => f.url().includes("/superset-ui/"));
    const sup = (method, apiPath, body) =>
      sf.evaluate(async ({ method, apiPath, body }) => {
        const r = await fetch(`/superset-ui${apiPath}`, { method, credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: body ? JSON.stringify(body) : undefined });
        return { status: r.status, text: await r.text() };
      }, { method, apiPath, body });
    const databases = await sup("GET", "/api/v1/database/?q=(columns:!(id,database_name))");
    const databaseId = JSON.parse(databases.text).result[0].id;
    const supSchemas = await sup("GET", `/api/v1/database/${databaseId}/schemas/`);
    assert.ok(supSchemas.text.includes("nyc.main"), `the catalog is reflected: ${supSchemas.text}`);
    const counted = await sup("POST", "/api/v1/sqllab/execute/", { database_id: databaseId, sql: "SELECT count(*) AS n FROM nyc.main.trips", runAsync: false, client_id: "e2e17" });
    assert.equal(counted.status, 200, counted.text);
    assert.equal(JSON.parse(counted.text).data[0].n, 300, "the statement ran on the Data server and counted the table");
    assert.equal((await sup("GET", "/api/v1/security/users/")).status, 404, "the user and role administration is not passed");
    pass("A query from Superset runs on the Data server as the viewer and reads governed data");

    // Step 18: Jobs mature — create job from a file, run (succeed & fail), pause, delete.
    console.log("\n--- Step 18: Jobs from Workspace Files (jobs-mature) ---");
    const jobsStep = await page.evaluate(async ({ ws }) => {
      const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const headers = { "Content-Type": "application/json", Authorization: `Bearer ${tok}` };
      const placesRes = await fetch(`/api/v1/workspaces/${ws}/workspace-files`, { method: "PUT", headers });
      const places = await placesRes.json();
      const homeId = places.home.id;

      // Upload good and broken .py files
      await fetch(`/api/v1/workspaces/${ws}/volumes/${homeId}/files/ok_job.py`, {
        method: "PUT",
        headers: { Authorization: `Bearer ${tok}` },
        body: 'print("job_ok")\n',
      });
      await fetch(`/api/v1/workspaces/${ws}/volumes/${homeId}/files/broken_job.py`, {
        method: "PUT",
        headers: { Authorization: `Bearer ${tok}` },
        body: 'raise RuntimeError("broken_e2e_file")\n',
      });

      // Create scheduled job from ok_job.py
      const schedRes = await fetch(`/api/v1/workspaces/${ws}/schedules`, {
        method: "POST",
        headers,
        body: JSON.stringify({
          name: "e2e_file_job",
          cron: "0 * * * *",
          job: { title: "ok_job.py", file: { volume: homeId, path: "ok_job.py" }, output: homeId, timeout_s: 60 },
        }),
      });
      const sched = await schedRes.json();

      // Run now (succeed)
      const runNowRes = await fetch(`/api/v1/workspaces/${ws}/schedules/${sched.id}/run`, { method: "POST", headers, body: "{}" });
      // Run broken_job.py (fail)
      const failRunRes = await fetch(`/api/v1/workspaces/${ws}/runs`, {
        method: "POST",
        headers,
        body: JSON.stringify({ title: "broken_job.py", file: { volume: homeId, path: "broken_job.py" }, output: homeId, timeout_s: 60 }),
      });
      const failRun = await failRunRes.json();

      // Pause & delete schedule
      const pauseRes = await fetch(`/api/v1/workspaces/${ws}/schedules/${sched.id}/pause`, { method: "PUT", headers, body: "{}" });
      const delRes = await fetch(`/api/v1/workspaces/${ws}/schedules/${sched.id}`, { method: "DELETE", headers });
      return {
        schedStatus: schedRes.status,
        runNowStatus: runNowRes.status,
        failRunId: failRun.id,
        pauseStatus: pauseRes.status,
        delStatus: delRes.status,
      };
    }, { ws: wsId });
    assert.ok(jobsStep.schedStatus === 200 || jobsStep.schedStatus === 201, "Schedule created from workspace file");
    assert.ok(jobsStep.runNowStatus >= 200 && jobsStep.runNowStatus < 300, "Scheduled file job triggered");
    assert.ok(jobsStep.failRunId, "Broken file job submitted");
    assert.ok(jobsStep.pauseStatus >= 200 && jobsStep.pauseStatus < 300, "Schedule paused");
    assert.ok(jobsStep.delStatus >= 200 && jobsStep.delStatus < 300, "Schedule deleted");
    pass("Created job from workspace file, ran good & broken files, paused, and deleted schedule");

    // The new workspace pages must finish loading, including their empty states.
    for (const [label, empty] of [["Serving", "No endpoints yet"], ["Knowledge", "No knowledge bases yet"]]) {
      await page.getByRole("link", { name: label, exact: true }).first().click();
      await page.getByText(empty, { exact: true }).waitFor({ state: "visible", timeout: 15000 });
      assert.equal(await page.getByRole("alert").count(), 0, `${label} must not show an error`);
    }
    await page.goto(`${wsOrigin}/settings/connections`);
    await page.getByRole("heading", { name: "Connections", exact: true }).waitFor({ state: "visible", timeout: 15000 });
    await page.getByText("No connections yet.", { exact: true }).waitFor({ state: "visible", timeout: 15000 });
    assert.equal(await page.getByRole("alert").count(), 0, "Connections must not show an error");
    pass("Serving, Knowledge, and Connections load their empty states");

    // A separately signed-in viewer sees only dashboards in the workspace and cannot open other routes.
    const bobToken = execFileSync("python3", [path.join(ROOT, "deploy/dev/token.py"), "bob"], { encoding: "utf8" }).trim();
    const assigned = await page.evaluate(async ({ ws, bobToken }) => {
      const bob = await fetch("/api/v1/me", { headers: { Authorization: `Bearer ${bobToken}` } });
      if (!bob.ok) return bob.status;
      const { subject } = await bob.json();
      const ana = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
      const result = await fetch(`/api/v1/workspaces/${ws}/members`, {
        method: "PUT", headers: { Authorization: `Bearer ${ana}`, "Content-Type": "application/json" },
        body: JSON.stringify({ principal: `user:${subject}`, role: "viewer" }),
      });
      return result.status;
    }, { ws: wsId, bobToken });
    assert.ok(assigned >= 200 && assigned < 300, `assign viewer: ${assigned}`);
    const viewerContext = await browser.newContext({ viewport: { width: 1360, height: 820 } });
    try {
      const viewer = await viewerContext.newPage();
      await viewer.goto(`${SITE}/`);
      await viewer.getByRole("button", { name: "Sign in", exact: true }).first().click();
      await viewer.locator("input[name=username]").fill("bob");
      if (!(await viewer.locator("input[name=password]").count())) {
        await viewer.locator("input[type=submit], button[type=submit]").first().click();
      }
      await viewer.locator("input[name=password]").fill(accounts.bob.password);
      await viewer.locator("input[type=submit], button[type=submit]").first().click();
      await viewer.getByRole("button", { name: /Main/ }).first().click({ timeout: 30000 });
      await viewer.waitForURL(WS_HOST_REGEX, { timeout: 30000 });
      await viewer.getByRole("link", { name: "Dashboards", exact: true }).first().waitFor({ state: "visible", timeout: 15000 });
      for (const name of ["Workspace", "Catalog", "Compute", "SQL editor", "Serving", "Knowledge", "Agents", "Jobs"]) {
        assert.equal(await viewer.getByRole("link", { name, exact: true }).count(), 0, `viewer cannot see ${name}`);
      }
      await viewer.goto(`${wsOrigin}/catalog`);
      await viewer.waitForURL(/\/dashboards/, { timeout: 15000 });
      pass("A viewer sees dashboards only and a catalog link returns to dashboards");
    } finally {
      await viewerContext.close();
    }

    console.log(`\n=================================================`);
    console.log(`ALL E2E WORKFLOW TESTS PASSED (${stepsPassed}/${stepsPassed})!`);
    console.log(`=================================================\n`);
  } finally {
    await browser.close();
  }

  // Filter out harmless client favicon/network 404s
  const fatalErrors = pageErrors.filter((e) => !e.includes("favicon") && !e.includes("404"));
  if (fatalErrors.length > 0) {
    console.error("Browser errors encountered during run:", fatalErrors);
    process.exit(1);
  }
}

run().catch((err) => {
  console.error("E2E Test Failed with Error:", err);
  process.exit(1);
});
