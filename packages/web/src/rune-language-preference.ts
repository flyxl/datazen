/** The one admitted Rune language preference. Session credentials remain
 * in the authenticated transport, never in WASM or a preference DTO. */
import { ApiError } from '@datazen/backend-client';
import type { RuneDispatch } from './rune-backend';

export interface LanguageLogin {
  organizationId: string;
  principalId: string;
}

export interface LanguagePreferencePort {
  read(): Promise<string>;
  write(expected: string, language: 'en' | 'zh-CN'): Promise<string>;
}

/** Deliver the server-confirmed raw language directly through the WASM boundary. */
export function withRuneLanguagePreference(
  dispatch: RuneDispatch,
  preference: LanguagePreferencePort,
): RuneDispatch {
  return async (operation, argument) => {
    if (operation === 'readBuiltinLanguage') {
      return preference.read();
    }
    if (operation === 'writeBuiltinLanguage') {
      if (typeof argument !== 'object' || argument === null || Array.isArray(argument)) {
        throw new ApiError('InvalidArgument', 'Choose a supported built-in language.');
      }
      const { expected, language } = argument as Record<string, unknown>;
      if (typeof expected !== 'string' || (language !== 'en' && language !== 'zh-CN')) {
        throw new ApiError('InvalidArgument', 'Choose a supported built-in language.');
      }
      return preference.write(expected, language);
    }
    return dispatch(operation, argument);
  };
}
