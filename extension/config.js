'use strict';

// Public OAuth client IDs (no secrets). Registered once by the project:
//  - googleWebClientId:  Google Cloud > Clients > "Web application",
//                        redirect URI https://ejmfiboikpnhbgfejgecdomlmmckoemb.chromiumapp.org/
//  - microsoftClientId:  Microsoft Entra > App registration (personal Microsoft accounts only),
//                        platform "Single-page application" with the same redirect URI
// Empty = sign-in with this provider is not set up in this build.
// The options page takes an own client ID under "Advanced".
self.CA_CONFIG = {
  googleWebClientId: '138485231941-sduh5qbc4c8kcm6cs2mklaqvd5oh4bgc.apps.googleusercontent.com', // Google web client 'Codehop Chrome extension'
  microsoftClientId: '503a5aa6-0d2d-43f5-a77a-74fdbd074b6b', // Entra app 'Codehop'
};
