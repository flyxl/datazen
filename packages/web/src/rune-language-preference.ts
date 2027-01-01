/** The one admitted Rune language preference. Session credentials remain
 * in the authenticated transport, never in WASM or a preference DTO. */
import { ApiError, type LanguagePreferencePort } from '@datazen/backend-client';
import type { RuneDispatch } from './rune-backend';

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
