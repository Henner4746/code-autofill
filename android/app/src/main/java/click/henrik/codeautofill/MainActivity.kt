package click.henrik.codeautofill

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.autofill.AutofillManager
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import java.util.Date

class MainActivity : Activity() {
    private lateinit var prefs: Prefs
    private lateinit var status: TextView
    private lateinit var codesBox: LinearLayout
    private lateinit var checks: LinearLayout
    private lateinit var accountsBox: LinearLayout
    private lateinit var advanced: LinearLayout
    private lateinit var urlField: EditText
    private lateinit var tokenField: EditText
    private val onCodes: () -> Unit = { runOnUiThread { renderCodes() } }
    private val fmt by lazy { android.text.format.DateFormat.getTimeFormat(this) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        prefs = Prefs(this)
        Notifier.channels(this)
        buildUi()
        // Only for a fresh start: after a rotation the same intent must not ask again.
        if (savedInstanceState == null) handlePairing(intent)
        if (SyncService.shouldRun(this)) SyncService.start(this)
    }

    @Deprecated("Activity-Ergebnis der Browser-Anmeldung (AppAuth)")
    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        Accounts.handleResult(this, requestCode, data) { p, error ->
            runOnUiThread {
                if (error == null) {
                    toast(getString(R.string.signin_ok, p.label))
                    SyncService.burst(this)
                } else {
                    toast(getString(R.string.signin_failed, p.label, error))
                }
                render()
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handlePairing(intent)
    }

    override fun onResume() {
        super.onResume()
        CodeRepo.listen(onCodes)
        // App geöffnet: wahrscheinlich wird gleich ein Code gebraucht -> kurz schneller abfragen
        SyncService.burst(this)
        render()
    }

    override fun onPause() {
        CodeRepo.unlisten(onCodes)
        super.onPause()
    }

    /**
     * codeautofill://pair?url=http://192.168.x.x:47823&token=... (sent from the PC via adb).
     * Any app or web page can fire this link, so nothing is stored until the user confirms, and
     * only hosts on the local network or Tailscale are accepted (see [Pairing]).
     */
    private fun handlePairing(intent: Intent?) {
        val uri = intent?.data ?: return
        if (uri.scheme != "codeautofill" || uri.host != "pair") return
        val url = uri.getQueryParameter("url").orEmpty()
        val token = uri.getQueryParameter("token").orEmpty()
        when (val check = Pairing.check(url, token)) {
            is Pairing.Check.Ok -> AlertDialog.Builder(this)
                .setTitle(getString(R.string.pair_confirm_title, check.display))
                .setMessage(getString(R.string.pair_confirm_text, check.display))
                .setPositiveButton(R.string.pair_confirm_button) { _, _ -> applyPairing(check) }
                .setNegativeButton(android.R.string.cancel, null)
                .show()
            is Pairing.Check.Rejected -> AlertDialog.Builder(this)
                .setTitle(R.string.pair_rejected_title)
                .setMessage(
                    when (check.reason) {
                        Pairing.Reason.HOST_NOT_ALLOWED -> getString(R.string.pair_rejected_host, check.display ?: "")
                        Pairing.Reason.BAD_TOKEN -> getString(R.string.pair_rejected_token)
                        Pairing.Reason.BAD_URL -> getString(R.string.pair_invalid)
                    },
                )
                .setPositiveButton(android.R.string.ok, null)
                .show()
        }
    }

    private fun applyPairing(ok: Pairing.Check.Ok) {
        prefs.url = ok.url
        prefs.token = ok.token
        urlField.setText(prefs.url)
        tokenField.setText(prefs.token)
        SyncService.start(this)
        toast(getString(R.string.paired))
        render()
    }

    // ---------------------------------------------------------------- Oberfläche

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    private fun text(s: String, size: Float = 15f, bold: Boolean = false) = TextView(this).apply {
        text = s
        textSize = size
        if (bold) setTypeface(typeface, Typeface.BOLD)
        setPadding(0, dp(6), 0, dp(6))
    }

    private fun button(label: String, onClick: () -> Unit) = Button(this).apply {
        text = label
        isAllCaps = false
        setOnClickListener { onClick() }
    }

    private fun buildUi() {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(24), dp(20), dp(24))
        }
        root.addView(text(getString(R.string.app_name), 26f, bold = true))
        root.addView(text(getString(R.string.tagline), 14f))

        root.addView(text(getString(R.string.section_accounts), 18f, bold = true))
        root.addView(text(getString(R.string.accounts_hint), 13f))
        accountsBox = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(accountsBox)

        root.addView(text(getString(R.string.section_codes), 18f, bold = true))
        codesBox = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(codesBox)

        root.addView(text(getString(R.string.section_setup), 18f, bold = true))
        checks = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(checks)

        root.addView(Switch(this).apply {
            text = getString(R.string.clipboard_switch)
            isChecked = prefs.clipboard
            setPadding(0, dp(10), 0, dp(10))
            setOnCheckedChangeListener { _, v -> prefs.clipboard = v }
        })

        advanced = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }
        val toggle = button(getString(R.string.advanced_show)) {}
        toggle.setOnClickListener {
            val show = advanced.visibility != View.VISIBLE
            advanced.visibility = if (show) View.VISIBLE else View.GONE
            toggle.text = getString(if (show) R.string.advanced_hide else R.string.advanced_show)
        }
        root.addView(toggle)
        root.addView(advanced)

        advanced.addView(text(getString(R.string.section_connection), 18f, bold = true))
        advanced.addView(text(getString(R.string.pc_hint), 13f))
        status = text("", 14f)
        advanced.addView(status)
        advanced.addView(text(getString(R.string.connection_hint), 13f))
        urlField = EditText(this).apply {
            hint = "http://192.168.178.x:47823"
            inputType = InputType.TYPE_TEXT_VARIATION_URI
            setText(prefs.url)
        }
        tokenField = EditText(this).apply {
            hint = getString(R.string.token_hint)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            setText(prefs.token)
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        }
        advanced.addView(urlField)
        advanced.addView(tokenField)
        advanced.addView(button(getString(R.string.save_connect)) {
            prefs.url = urlField.text.toString()
            prefs.token = tokenField.text.toString()
            if (prefs.configured) SyncService.start(this)
            toast(getString(R.string.saved))
            render()
        })

        // Eigene OAuth-Client-IDs (z. B. persönliches Google-Projekt ohne Warnhinweis)
        advanced.addView(text(getString(R.string.section_accounts), 18f, bold = true))
        for (p in Provider.entries) {
            val field = EditText(this).apply {
                hint = getString(if (p == Provider.GOOGLE) R.string.client_id_google else R.string.client_id_microsoft)
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                setText(prefs.clientIdOverride(p))
                importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            }
            advanced.addView(field)
            field.setOnFocusChangeListener { _, has ->
                if (!has) {
                    prefs.setClientIdOverride(p, field.text.toString())
                    renderAccounts()
                }
            }
        }

        setContentView(ScrollView(this).apply { addView(root) })
    }

    private fun renderAccounts() {
        accountsBox.removeAllViews()
        for (p in Provider.entries) {
            val signedIn = Accounts.isSignedIn(this, p)
            val needsReauth = signedIn && Accounts.needsReauth(this, p)
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            val who = Accounts.email(this, p)
            val label = when {
                needsReauth -> getString(R.string.needs_reauth, p.label, who ?: getString(R.string.signed_in))
                signedIn -> getString(R.string.signed_in_as, p.label, who ?: getString(R.string.signed_in))
                else -> p.label
            }
            val color = if (needsReauth) 0xFFB26A00.toInt() else 0xFF2E7D32.toInt()
            row.addView(text(label, 15f).apply { if (signedIn) setTextColor(color) }, LinearLayout.LayoutParams(0, -2, 1f))
            if (needsReauth) {
                // Sign-in expired or revoked: polling for this account is paused until the user signs in again
                row.addView(button(getString(R.string.sign_in_again)) {
                    if (!Accounts.isConfigured(this, p)) toast(getString(R.string.not_configured, p.label))
                    else Accounts.signIn(this, p)
                })
            }
            if (signedIn) {
                row.addView(button(getString(R.string.sign_out)) {
                    Accounts.signOut(this, p)
                    SyncService.wake()
                    if (p == Provider.MICROSOFT) toast(getString(R.string.signed_out_microsoft))
                    renderAccounts()
                })
            } else {
                row.addView(button(getString(R.string.signin_with, p.label)) {
                    if (!Accounts.isConfigured(this, p)) toast(getString(R.string.not_configured, p.label))
                    else Accounts.signIn(this, p)
                })
            }
            accountsBox.addView(row)
            if (p == Provider.GOOGLE && !signedIn) accountsBox.addView(text(getString(R.string.google_unverified_hint), 12f).apply { alpha = 0.7f })
        }
    }

    private fun render() {
        renderAccounts()
        val last = prefs.lastSync
        status.setTextColor(
            when {
                !prefs.configured -> 0xFF757575.toInt()
                prefs.lastError.isNotEmpty() -> 0xFFC62828.toInt()
                last > 0 && System.currentTimeMillis() - last < 90_000 -> 0xFF2E7D32.toInt()
                else -> 0xFFB26A00.toInt()
            },
        )
        status.text = when {
            !prefs.configured -> getString(R.string.status_unpaired)
            prefs.lastError.isNotEmpty() -> getString(R.string.status_error, prefs.lastError)
            last > 0 && System.currentTimeMillis() - last < 90_000 -> getString(R.string.status_connected, prefs.url)
            else -> getString(R.string.status_connecting, prefs.url)
        }
        renderChecks()
        renderCodes()
    }

    private fun renderChecks() {
        checks.removeAllViews()
        val smsOk = checkSelfPermission(Manifest.permission.RECEIVE_SMS) == PackageManager.PERMISSION_GRANTED
        val notifOk = Build.VERSION.SDK_INT < 33 ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        val batteryOk = getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)
        val afm = getSystemService(AutofillManager::class.java)
        val autofillOk = afm?.hasEnabledAutofillServices() == true

        fun row(ok: Boolean, label: String, action: String, onClick: () -> Unit) {
            checks.addView(LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(text(label, 14f), LinearLayout.LayoutParams(0, -2, 1f))
                if (ok) addView(text(getString(R.string.done), 13f).apply { setTextColor(0xFF2E7D32.toInt()) })
                else addView(button(action, onClick))
            })
        }
        row(smsOk, getString(R.string.check_sms), getString(R.string.allow)) {
            requestPermissions(arrayOf(Manifest.permission.RECEIVE_SMS), 1)
            // Android 13+: Bei per APK installierten Apps ist SMS evtl. "eingeschränkt" -> App-Info öffnen
            if (shouldShowRequestPermissionRationale(Manifest.permission.RECEIVE_SMS).not()) {
                toast(getString(R.string.restricted_hint))
            }
        }
        row(notifOk, getString(R.string.check_notifications), getString(R.string.allow)) {
            if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
        }
        row(batteryOk, getString(R.string.check_background), getString(R.string.configure)) {
            @SuppressLint("BatteryLife")
            val i = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName"))
            startActivity(i)
        }
        row(autofillOk, getString(R.string.check_autofill), getString(R.string.enable)) {
            startActivity(Intent(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, Uri.parse("package:$packageName")))
        }
    }

    private fun renderCodes() {
        codesBox.removeAllViews()
        val list = CodeRepo.recent()
        if (list.isEmpty()) {
            codesBox.addView(text(getString(R.string.no_codes), 14f))
            return
        }
        for (c in list) {
            codesBox.addView(LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), dp(10), dp(12), dp(10))
                isClickable = true
                setOnClickListener { CodeRepo.copy(this@MainActivity, c.code, c.expiresAt) }
                addView(TextView(this@MainActivity).apply {
                    text = c.code
                    textSize = 24f
                    letterSpacing = 0.08f
                    typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
                })
                addView(TextView(this@MainActivity).apply {
                    val meta = getString(R.string.code_meta, c.label, fmt.format(Date(c.receivedAt)))
                    text = Notifier.cautionText(this@MainActivity, Policy.caution(c))?.let { "$it · $meta" } ?: meta
                    textSize = 13f
                    alpha = 0.7f
                })
            })
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        render()
    }

    private fun toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_LONG).show()
}
