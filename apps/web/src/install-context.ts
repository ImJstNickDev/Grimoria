type InstallContext = 'studio' | 'home-screen' | 'safari-dock' | 'firefox-android' | 'browser';

export function getInstallContext({ userAgent, vendor, maxTouchPoints }: Pick<Navigator, 'userAgent' | 'vendor' | 'maxTouchPoints'>): InstallContext {
  const studioProduct = /(?:^|\s)GrimoriaStudio\/\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?(?=\s|$)/;
  if (studioProduct.test(userAgent)) return 'studio';

  const safari = vendor === 'Apple Computer, Inc.' && /\bVersion\/\d[^ ]* .*\bSafari\/\d/.test(userAgent);
  if (safari) {
    // iPad Safari can use the same user agent as Safari on Mac.
    const hasHomeScreen = /\b(?:iPad|iPhone|iPod)\b/.test(userAgent) || maxTouchPoints > 1;
    return hasHomeScreen ? 'home-screen' : 'safari-dock';
  }

  if (/\b(?:CriOS|FxiOS|EdgiOS)\/\d/.test(userAgent)) return 'home-screen';
  if (/\bAndroid\b/.test(userAgent) && /\bFirefox\/\d/.test(userAgent)) return 'firefox-android';
  return 'browser';
}
