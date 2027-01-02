/**
 * The Settings domain client (form-split F3).
 *
 * Two generic methods, one contract: shared, form-factor-independent settings. The
 * desktop projection (`DesktopSettings extends SharedSettings`) is the F4
 * demonstration domain — until then this client delegates 1:1, same as every
 * other domain.
 *
 * A domain client is independently importable
 * (`import { createSettingsMethods } from '@datazen/backend-client'`), composes
 * into the facade through `clients.ts`, and owns exactly its slice of
 * `MethodMap` — the slice is declared here and intersected into the map in
 * `transport.ts`, so this file is the only place a Settings method can be
 * added without the port noticing. The separate login-bound language port
 * below and the bound SQL-snippet port are deliberately not generic MethodMap operations.
 */

import type { BackendGuard } from './guard';
import type { BackendTransport } from './transport';
import type { IdentityMethodMap } from './identityClient';
import type { SharedSettings } from './settings';

/** The Settings slice of `MethodMap`. */
export interface SettingsMethodMap {
  getSettings: { request: undefined; response: SharedSettings };
  saveSettings: { request: { settings: SharedSettings }; response: SharedSettings };
}

/** The Settings domain client surface. */
export interface SettingsClient {
  getSettings(): Promise<SharedSettings>;
  saveSettings(settings: SharedSettings): Promise<SharedSettings>;
}

/** The existing authenticated identity, without session credentials. */
export type LanguageLogin = Pick<
  IdentityMethodMap['getPlatformIdentity']['response'],
  'organizationId' | 'principalId'
>;

export type BuiltinLanguagePreference = 'en' | 'zh-CN';

/** Scope is an assertion; the server selects the organization from the actual login. */
export interface LanguagePreferenceUpdate extends LanguageLogin {
  expected: string;
  language: BuiltinLanguagePreference;
}

/** Reads preserve any existing/custom raw value until an explicit built-in choice. */
export interface LanguagePreferenceReceipt extends LanguageLogin {
  language: string;
}

export function isLanguagePreferenceReceipt(value: unknown): value is LanguagePreferenceReceipt {
  return typeof value === 'object' && value !== null &&
    'organizationId' in value && typeof value.organizationId === 'string' &&
    'principalId' in value && typeof value.principalId === 'string' &&
    'language' in value && typeof value.language === 'string';
}

/**
 * Dedicated settings client bound to the mounted authenticated login. Unlike
 * the generic MethodMap, this capability never accepts a freshly rotated
 * login token on behalf of an older page. The expected value is a narrow CAS,
 * not the last-write-wins whole settings document.
 */
export interface LanguagePreferencePort {
  read(): Promise<string>;
  write(expected: string, language: BuiltinLanguagePreference): Promise<string>;
}

/** The mounted Rune login owns these exact row/leaf requests. Raw bytes cross the
 * WASM boundary once; the strict shared Rust row/mutation contract validates
 * identity, content and the authoritative response before the UI publishes it.
 * current() is a local admission check, not an HTTP method. */
export interface BoundSettingsPort {
  current(): boolean;
  inventory(): Promise<Uint8Array>;
  mutate(encodedUpdate: string): Promise<Uint8Array>;
}

export type SqlSnippetPort = BoundSettingsPort;
export type EditorPreferencePort = BoundSettingsPort;

/** Build the Settings domain client over a transport. */
export function createSettingsMethods(
  transport: BackendTransport,
  guard: BackendGuard,
): SettingsClient {
  return {
    getSettings: () => guard('getSettings', () => transport.call('getSettings', undefined)),
    saveSettings: (settings) =>
      guard('saveSettings', () => transport.call('saveSettings', { settings })),
  };
}

/** Compile-time: every Settings map key is served by this domain client. */
type Assert<T extends true> = T;
export type SettingsClientCoversMap = Assert<
  keyof SettingsMethodMap extends keyof SettingsClient ? true : false
>;
