export function externalLinkTarget(): '_self' | '_blank' {
  // The Android shell hands user-initiated HTTPS navigation to the browser.
  return /\bAliasAgentAndroid\/1\b/.test(navigator.userAgent) ? '_self' : '_blank';
}
