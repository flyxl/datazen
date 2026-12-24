import fs from 'node:fs';
import path from 'node:path';
import { expect, browser, $ } from '@wdio/globals';
import { invokeBackend, openSettingsInMainWindow } from '../helpers.js';
import { t } from '../i18n.js';

type AiSettingsConfig = {
  activeProfileId: string;
  profiles: Array<{ id: string; name: string }>;
  globalInstructions: string;
  promptTemplates: unknown[];
  memory: {
    enabled: boolean;
    autoLearn: boolean;
    cloudPolicy: string;
    privacyAcknowledged: boolean;
  };
  skills?: {
    enabled: boolean;
    customDir: string | null;
    autoUse: boolean;
    selected: string[];
  };
};

type HostSettings = {
  contextDir: string;
  aiPluginToolIds: string[];
  aiWorkflowToolIds: string[];
  theme?: { mode?: string };
};

type MemoryFixture = {
  id: string;
  scopeType: 'user';
  scopeId: string;
  kind: string;
  subject: string;
  content: string;
  source: string;
  confidence: number;
  sensitivity: string;
  status: string;
};

type MemoryPage = {
  entries: Array<{ id: string; status: string; subject: string; content: string }>;
};

const GLOBAL_INSTRUCTIONS = 'Use only deterministic synthetic fixtures in this local test.';
const themeMode: 'light' | 'dark' = process.env.E2E_THEME_MODE === 'dark' ? 'dark' : 'light';

async function readAiSettings(): Promise<AiSettingsConfig> {
  return invokeBackend<AiSettingsConfig>('ai_get_settings_config');
}

async function readHostSettings(): Promise<HostSettings> {
  return invokeBackend<HostSettings>('get_host_settings');
}

describe(`Settings → AI context, memory, skills and bridge ${themeMode} (React/Tauri headless)`, () => {
  it(`keeps the full stack scrollable and persists only synthetic local settings in ${themeMode}`, async () => {
    const dataDirectory = process.env.DATAZEN_DATA_DIR;
    expect(dataDirectory).toBeTruthy();
    const encryptedPath = path.join(dataDirectory!, 'ai_config.enc');
    const skillDirectory = path.join(dataDirectory!, 'e2e-skills');
    const contextDirectory = path.join(dataDirectory!, 'e2e-context-dir');
    fs.mkdirSync(skillDirectory, { recursive: true });
    fs.mkdirSync(contextDirectory, { recursive: true });

    await browser.setWindowSize(960, 640);
    await openSettingsInMainWindow('ai');
    expect((await readHostSettings()).theme?.mode).toBe(themeMode);
    const settingsContent = await $('[data-testid="settings-content"]');
    await settingsContent.waitForDisplayed({ timeout: 10000 });
    const screenshotOutput = process.env.DATAZEN_AI_SETTINGS_SCREENSHOT;
    if (screenshotOutput) {
      fs.mkdirSync(path.dirname(path.resolve(screenshotOutput)), { recursive: true });
      await browser.saveScreenshot(path.resolve(screenshotOutput));
    }

    const layout = await browser.execute(() => {
      const content = document.querySelector<HTMLElement>('[data-testid="settings-content"]');
      const order = [
        'ai-context-directory',
        'ai-context-settings',
        'ai-skills-section',
        'ai-memory-settings',
        'ai-tool-bridge-section',
        'ai-models-empty',
      ];
      const sections = order.map((id) => {
        const element = document.querySelector<HTMLElement>(`[data-testid="${id}"]`);
        if (!element) throw new Error(`Missing AI settings surface ${id}`);
        const rect = element.getBoundingClientRect();
        return { id, top: rect.top, left: rect.left, width: rect.width, height: rect.height };
      });
      return {
        viewport: [window.innerWidth, window.innerHeight],
        client: [content?.clientWidth ?? 0, content?.clientHeight ?? 0],
        scroll: [content?.scrollWidth ?? 0, content?.scrollHeight ?? 0],
        sections,
      };
    });
    expect(layout.viewport).toEqual([960, 640]);
    expect(layout.scroll[1]).toBeGreaterThan(layout.client[1]);
    expect(layout.scroll[0]).toBeLessThanOrEqual(layout.client[0]);
    expect(layout.sections.map((section) => section.id)).toEqual([
      'ai-context-directory',
      'ai-context-settings',
      'ai-skills-section',
      'ai-memory-settings',
      'ai-tool-bridge-section',
      'ai-models-empty',
    ]);
    const layoutOutput = process.env.DATAZEN_AI_SETTINGS_LAYOUT_OUT;
    if (layoutOutput) {
      fs.mkdirSync(path.dirname(path.resolve(layoutOutput)), { recursive: true });
      const contextElements = await browser.execute(() => {
        const root = document.querySelector<HTMLElement>('[data-testid="ai-context-settings"]');
        if (!root) throw new Error('Missing AI context settings root');
        const metric = (element: HTMLElement, index: number) => {
          const rect = element.getBoundingClientRect();
          return {
            id: element.dataset.testid ?? `direct-child-${index}`,
            left: rect.left,
            top: rect.top,
            width: rect.width,
            height: rect.height,
          };
        };
        return {
          children: Array.from(root.children).map((element, index) => ({
            ...metric(element as HTMLElement, index),
            nested: Array.from(element.children).map((nested, nestedIndex) =>
              metric(nested as HTMLElement, nestedIndex),
            ),
          })),
          keyed: Array.from(root.querySelectorAll<HTMLElement>('[data-testid]')).map((element) =>
            metric(element, -1),
          ),
        };
      });
      const skillsElements = await browser.execute(() => {
        const root = document.querySelector<HTMLElement>('[data-testid="ai-skills-section"]');
        if (!root) throw new Error('Missing AI Skills section root');
        const metric = (element: HTMLElement, index: number) => {
          const rect = element.getBoundingClientRect();
          return {
            id: element.dataset.testid ?? `direct-child-${index}`,
            left: rect.left,
            top: rect.top,
            width: rect.width,
            height: rect.height,
          };
        };
        return {
          children: Array.from(root.children).map((element, index) =>
            metric(element as HTMLElement, index),
          ),
          keyed: Array.from(root.querySelectorAll<HTMLElement>('[data-testid]')).map((element) =>
            metric(element, -1),
          ),
        };
      });
      const memoryElements = await browser.execute(() =>
        Array.from(document.querySelectorAll<HTMLElement>('[data-testid^="ai-memory-"]')).map(
          (element) => {
            const rect = element.getBoundingClientRect();
            return {
              id: element.dataset.testid,
              left: rect.left,
              top: rect.top,
              width: rect.width,
              height: rect.height,
            };
          },
        ),
      );
      const memoryStructure = await browser.execute(() => {
        const keys = [
          'ai-memory-settings',
          'ai-memory-settings-card',
          'ai-memory-policy-meta',
          'ai-memory-privacy',
        ];
        return keys.map((id) => {
          const root = document.querySelector<HTMLElement>(`[data-testid="${id}"]`);
          if (!root) throw new Error(`Missing memory layout element ${id}`);
          const metric = (element: HTMLElement, index: number) => {
            const rect = element.getBoundingClientRect();
            return {
              id: element.dataset.testid ?? `direct-child-${index}`,
              left: rect.left,
              top: rect.top,
              width: rect.width,
              height: rect.height,
            };
          };
          return {
            ...metric(root, -1),
            children: Array.from(root.children).map((element, index) => ({
              ...metric(element as HTMLElement, index),
              nested: Array.from(element.children).map((nested, nestedIndex) =>
                metric(nested as HTMLElement, nestedIndex),
              ),
            })),
          };
        });
      });
      const toolBridgeElements = await browser.execute(() =>
        Array.from(
          document.querySelectorAll<HTMLElement>(
            '[data-testid^="ai-tool-bridge-"], [data-testid^="ai-plugin-tool-"], [data-testid^="ai-workflow-tool-"]',
          ),
        ).map((element) => {
          const rect = element.getBoundingClientRect();
          return {
            id: element.dataset.testid,
            left: rect.left,
            top: rect.top,
            width: rect.width,
            height: rect.height,
          };
        }),
      );
      const modelElements = await browser.execute(() =>
        Array.from(document.querySelectorAll<HTMLElement>('[data-testid^="ai-models-"]')).map(
          (element) => {
            const rect = element.getBoundingClientRect();
            return {
              id: element.dataset.testid,
              left: rect.left,
              top: rect.top,
              width: rect.width,
              height: rect.height,
            };
          },
        ),
      );
      fs.writeFileSync(
        path.resolve(layoutOutput),
        `${JSON.stringify(
          {
            ...layout,
            theme: themeMode,
            contextElements,
            skillsElements,
            memoryElements,
            memoryStructure,
            toolBridgeElements,
            modelElements,
          },
          null,
          2,
        )}\n`,
      );
    }

    const emptyModels = await $('[data-testid="ai-models-empty"]');
    await emptyModels.waitForDisplayed({ timeout: 10000 });
    await $('[data-testid="ai-skills-disabled"]').waitForDisplayed({ timeout: 10000 });
    await $('[data-testid="ai-memory-disabled-note"]').waitForDisplayed({ timeout: 10000 });

    const contextDirInput = await $('[data-testid="ai-context-dir-input"]');
    await contextDirInput.setValue(contextDirectory);
    await $('[data-testid="ai-context-dir-save"]').click();
    await browser.waitUntil(
      async () => (await readHostSettings()).contextDir === contextDirectory,
      {
        timeout: 10000,
        timeoutMsg: 'AI context directory did not persist to host settings',
      },
    );

    const context = await $('[data-testid="ai-global-instructions"]');
    await context.scrollIntoView();
    await context.setValue(GLOBAL_INSTRUCTIONS);
    const saveContext = await $('[data-testid="ai-context-save"]');
    await saveContext.scrollIntoView();
    await saveContext.click();
    await browser.waitUntil(
      async () => {
        const settings = await readAiSettings();
        return settings.globalInstructions === GLOBAL_INSTRUCTIONS;
      },
      {
        timeout: 10000,
        timeoutMsg: 'Synthetic AI context instructions did not persist',
      },
    );

    const skills = await $('[data-testid="ai-skills-dir"]');
    await skills.scrollIntoView();
    await skills.setValue(skillDirectory);
    const saveSkillDirectory = await $('[data-testid="ai-skills-dir-save"]');
    await saveSkillDirectory.click();
    await browser.waitUntil(
      async () => {
        const settings = await readAiSettings();
        return settings.skills?.customDir === skillDirectory;
      },
      {
        timeout: 10000,
        timeoutMsg: 'Isolated AI Skills directory did not persist',
      },
    );

    const memory = await $('[data-testid="ai-memory-enabled"]');
    await memory.scrollIntoView();
    await memory.click();
    const firstUse = await $('[data-testid="ai-memory-first-use"]');
    await firstUse.waitForDisplayed({ timeout: 5000 });
    const encryptedBeforeCancel = fs.existsSync(encryptedPath)
      ? fs.readFileSync(encryptedPath)
      : Buffer.alloc(0);
    await $('[data-testid="ai-memory-first-use-cancel"]').click();
    await firstUse.waitForDisplayed({ reverse: true, timeout: 5000 });
    expect(fs.readFileSync(encryptedPath).equals(encryptedBeforeCancel)).toBe(true);
    expect((await readAiSettings()).memory).toMatchObject({
      enabled: false,
      privacyAcknowledged: false,
    });

    await memory.click();
    await $('[data-testid="ai-memory-first-use-confirm"]').click();
    await browser.waitUntil(
      async () => {
        const settings = await readAiSettings();
        return settings.memory.enabled && settings.memory.privacyAcknowledged;
      },
      {
        timeout: 10000,
        timeoutMsg: 'AI memory first-use acknowledgement did not persist',
      },
    );

    await browser.setWindowSize(640, 640);
    await browser.refresh();
    await openSettingsInMainWindow('ai');
    const restoredContext = await $('[data-testid="ai-global-instructions"]');
    await restoredContext.waitForDisplayed({ timeout: 10000 });
    expect(await restoredContext.getValue()).toBe(GLOBAL_INSTRUCTIONS);
    expect(await (await $('[data-testid="ai-context-dir-input"]')).getValue()).toBe(
      contextDirectory,
    );
    expect(await (await $('[data-testid="ai-memory-enabled"]')).getAttribute('aria-checked')).toBe(
      'true',
    );
    expect(await (await $('[data-testid="ai-skills-enabled"]')).getAttribute('aria-checked')).toBe(
      'false',
    );

    const restored = await readAiSettings();
    expect(restored.profiles).toEqual([]);
    expect(restored.globalInstructions).toBe(GLOBAL_INSTRUCTIONS);
    expect(restored.memory).toMatchObject({ enabled: true, privacyAcknowledged: true });
    expect(restored.skills?.customDir).toBe(skillDirectory);
    expect((await readHostSettings()).contextDir).toBe(contextDirectory);
    const ciphertext = fs.readFileSync(encryptedPath);
    expect(ciphertext.toString('latin1')).not.toContain(GLOBAL_INSTRUCTIONS);
    expect(ciphertext.length).toBeGreaterThan(0);

    const pluginsEmpty = await $('[data-testid="ai-tool-bridge-section"]');
    await pluginsEmpty.scrollIntoView();
    expect(await pluginsEmpty.getText()).toContain(t('settings.ai.toolsNoPlugins'));

    const workflowToggles = await $$('[data-testid^="ai-workflow-tool-"]');
    expect(workflowToggles.length).toBeGreaterThan(0);
    const workflowTestId = await workflowToggles[0]!.getAttribute('data-testid');
    expect(workflowTestId).toMatch(/^ai-workflow-tool-.+/);
    const workflowId = workflowTestId!.slice('ai-workflow-tool-'.length);
    expect(await workflowToggles[0]!.getAttribute('aria-checked')).toBe('false');
    expect(await readHostSettings()).toMatchObject({
      aiPluginToolIds: [],
      aiWorkflowToolIds: [],
    });

    await workflowToggles[0]!.click();
    await browser.waitUntil(
      async () => {
        const settings = await readHostSettings();
        return settings.aiWorkflowToolIds.includes(workflowId);
      },
      {
        timeout: 10000,
        timeoutMsg: 'AI workflow bridge opt-in did not persist to host settings',
      },
    );

    await browser.refresh();
    await openSettingsInMainWindow('ai');
    const restoredWorkflow = await $(`[data-testid="${workflowTestId}"]`);
    await restoredWorkflow.waitForDisplayed({ timeout: 10000 });
    expect(await restoredWorkflow.getAttribute('aria-checked')).toBe('true');
    await restoredWorkflow.click();
    await browser.waitUntil(
      async () => {
        const settings = await readHostSettings();
        return !settings.aiWorkflowToolIds.includes(workflowId);
      },
      {
        timeout: 10000,
        timeoutMsg: 'Disabling the AI workflow bridge did not persist to host settings',
      },
    );

    const memoryFixturePath = path.resolve('e2e/fixtures/ai-memory-management.json');
    const memoryFixtures = JSON.parse(
      fs.readFileSync(memoryFixturePath, 'utf8'),
    ) as MemoryFixture[];
    await Promise.all(
      memoryFixtures.map((memoryFixture) =>
        invokeBackend('ai_memory_create', {
          input: {
            id: memoryFixture.id,
            scopeType: memoryFixture.scopeType,
            scopeId: memoryFixture.scopeId,
            kind: memoryFixture.kind,
            subject: memoryFixture.subject,
            content: memoryFixture.content,
            source: memoryFixture.source,
            confidence: memoryFixture.confidence,
            sensitivity: memoryFixture.sensitivity,
            status: memoryFixture.status,
          },
        }),
      ),
    );
    await $('[data-testid="ai-memory-refresh"]').click();
    const memoryConfirmRow = await $('[data-testid="ai-memory-row-fixture-candidate-confirm"]');
    await memoryConfirmRow.waitForDisplayed({ timeout: 10000 });

    const readMemoryPage = () => invokeBackend<MemoryPage>('ai_memory_list', { limit: 200 });
    await $('[data-testid="ai-memory-confirm-fixture-candidate-confirm"]').click();
    await browser.waitUntil(
      async () => {
        const page = await readMemoryPage();
        return page.entries.some(
          (entry) => entry.id === 'fixture-candidate-confirm' && entry.status === 'active',
        );
      },
      {
        timeout: 10000,
        timeoutMsg: 'Confirming a React memory candidate did not persist',
      },
    );

    await $('[data-testid="ai-memory-reject-fixture-candidate-reject"]').click();
    await browser.waitUntil(
      async () => {
        const page = await readMemoryPage();
        return page.entries.some(
          (entry) => entry.id === 'fixture-candidate-reject' && entry.status === 'rejected',
        );
      },
      {
        timeout: 10000,
        timeoutMsg: 'Rejecting a React memory candidate did not persist',
      },
    );

    const editMemory = await $('[data-testid="ai-memory-edit-fixture-active-edit"]');
    await editMemory.scrollIntoView();
    await editMemory.click();
    const editedSubject = 'Fixture active edit updated';
    const editedContent = 'Synthetic content after the React edit.';
    const editSubject = await $('[data-testid="ai-memory-edit-subject"]');
    await editSubject.setValue(editedSubject);
    await (await $('[data-testid="ai-memory-edit-content"]')).setValue(editedContent);
    await $('[data-testid="ai-memory-edit-save"]').click();
    await browser.waitUntil(
      async () => {
        const page = await readMemoryPage();
        return page.entries.some(
          (entry) =>
            entry.id === 'fixture-active-edit' &&
            entry.subject === editedSubject &&
            entry.content === editedContent,
        );
      },
      {
        timeout: 10000,
        timeoutMsg: 'Editing a React memory row did not persist',
      },
    );

    const deleteMemory = await $('[data-testid="ai-memory-delete-fixture-active-delete"]');
    await deleteMemory.scrollIntoView();
    await deleteMemory.click();
    await browser.waitUntil(
      async () => {
        const page = await readMemoryPage();
        return !page.entries.some((entry) => entry.id === 'fixture-active-delete');
      },
      {
        timeout: 10000,
        timeoutMsg: 'Deleting a React memory row did not persist',
      },
    );

    await browser.refresh();
    await openSettingsInMainWindow('ai');
    await browser.waitUntil(
      async () => {
        const page = await readMemoryPage();
        const edited = page.entries.find((entry) => entry.id === 'fixture-active-edit');
        return (
          page.entries.some(
            (entry) => entry.id === 'fixture-candidate-confirm' && entry.status === 'active',
          ) &&
          page.entries.some(
            (entry) => entry.id === 'fixture-candidate-reject' && entry.status === 'rejected',
          ) &&
          edited?.subject === editedSubject &&
          !page.entries.some((entry) => entry.id === 'fixture-active-delete')
        );
      },
      {
        timeout: 10000,
        timeoutMsg: 'React AI memory management changes did not survive a Tauri restart',
      },
    );
  });
});
