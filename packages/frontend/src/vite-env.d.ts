/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_E2E_UPDATER_FIXTURE?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
