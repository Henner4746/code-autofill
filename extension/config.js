'use strict';

// Öffentliche OAuth-Client-IDs (keine Geheimnisse). Werden einmalig vom Projekt registriert:
//  - googleWebClientId:  Google Cloud > Clients > "Web application",
//                        Redirect-URI https://ejmfiboikpnhbgfejgecdomlmmckoemb.chromiumapp.org/
//  - microsoftClientId:  Microsoft Entra > App-Registrierung (nur persönliche Microsoft-Konten),
//                        Plattform "Single-page application" mit derselben Redirect-URI
// Leer = Anmeldung bei diesem Anbieter ist in dieser Ausgabe noch nicht eingerichtet.
// In den Einstellungen kann unter "Erweitert" eine eigene Client-ID eingetragen werden.
self.CA_CONFIG = {
  googleWebClientId: '138485231941-sduh5qbc4c8kcm6cs2mklaqvd5oh4bgc.apps.googleusercontent.com', // Google web client 'Codehop Chrome extension'
  microsoftClientId: '503a5aa6-0d2d-43f5-a77a-74fdbd074b6b', // Entra app 'Codehop'
};
