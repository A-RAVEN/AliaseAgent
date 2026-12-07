export const PHONE_QUERY = '(width < 640px)';

export function isPhoneViewport(): boolean {
  return typeof window !== 'undefined' && window.matchMedia?.(PHONE_QUERY).matches === true;
}
