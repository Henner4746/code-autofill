'use strict';

// Names that setup, doctor and scripts/autostart.ps1 must agree on, plus the pre-rename ones they still recognise.
const APP_NAME = 'Codehop';
const TASK_NAME = 'Codehop'; // keep in step with $taskName in scripts/autostart.ps1
const LEGACY_TASK_NAME = 'Code Autofill';
const FIREWALL_RULE = 'Codehop companion';
const LEGACY_FIREWALL_RULE = 'Code Autofill';

/** A Microsoft Entra application (client) ID: a GUID in its 8-4-4-4-12 form. */
function isClientId(id) {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(String(id || ''));
}

module.exports = { APP_NAME, TASK_NAME, LEGACY_TASK_NAME, FIREWALL_RULE, LEGACY_FIREWALL_RULE, isClientId };
